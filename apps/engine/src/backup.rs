//! Private, versioned local snapshots. Checksums detect corruption, not malicious forgery.
use crate::{
    blob::{MAX_BLOB, validate},
    store::Store,
};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    ffi::CString,
    fs::{self, DirBuilder, File, OpenOptions},
    io::{Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};
use uuid::Uuid;
const MAX_DATABASE: u64 = 512 * 1024 * 1024;
const MAX_MANIFEST: u64 = 16 * 1024 * 1024;
const MAX_OBJECTS: usize = 100_000;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Object {
    hash: String,
    size: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    metadata_hash: String,
    metadata_size: u64,
    objects: Vec<Object>,
}

fn read_file(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    ensure!(
        file.metadata()?.is_file(),
        "snapshot entry must be a regular file"
    );
    Ok(file)
}
fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    read_file(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "snapshot entry exceeds limit");
    Ok(bytes)
}
fn fingerprint(path: &Path, limit: u64) -> Result<(String, u64)> {
    let mut file = read_file(path)?;
    let mut sha = Sha256::new();
    let mut size = 0;
    let mut buffer = [0; 65536];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        ensure!(size <= limit, "snapshot entry exceeds limit");
        sha.update(&buffer[..n]);
    }
    Ok((format!("{:x}", sha.finalize()), size))
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}
fn copy_verified(
    source: &Path,
    destination: &Path,
    expected: &str,
    size: u64,
    limit: u64,
) -> Result<()> {
    ensure!(size <= limit, "snapshot entry exceeds limit");
    let mut input = read_file(source)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(destination)?;
    let mut sha = Sha256::new();
    let mut total = 0;
    let mut buffer = [0; 65536];
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure!(total <= size, "snapshot entry grew during copy");
        sha.update(&buffer[..n]);
        output.write_all(&buffer[..n])?;
    }
    ensure!(
        total == size && format!("{:x}", sha.finalize()) == expected,
        "snapshot copy integrity failure"
    );
    output.sync_all()?;
    Ok(())
}
fn private_dir(path: &Path) -> Result<()> {
    DirBuilder::new().mode(0o700).create(path)?;
    Ok(())
}
fn directory(path: &Path) -> Result<()> {
    ensure!(
        fs::symlink_metadata(path)?.is_dir(),
        "snapshot directory must not be a symlink"
    );
    Ok(())
}
struct Staging {
    path: Option<PathBuf>,
}
impl Staging {
    fn new(destination: &Path) -> Result<Self> {
        ensure!(
            fs::symlink_metadata(destination)
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
            "destination already exists or is inaccessible"
        );
        let parent = destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        directory(parent)?;
        let path = parent.join(format!(".mail-engine-snapshot-{}", Uuid::new_v4()));
        private_dir(&path)?;
        Ok(Self { path: Some(path) })
    }
    fn path(&self) -> &Path {
        self.path.as_deref().unwrap()
    }
    fn publish(mut self, destination: &Path) -> Result<()> {
        File::open(self.path())?.sync_all()?;
        let from = CString::new(self.path().as_os_str().as_bytes())?;
        let to = CString::new(destination.as_os_str().as_bytes())?;
        // Both calls atomically reject an existing destination, including an empty directory.
        #[cfg(target_os = "macos")]
        let result = unsafe {
            libc::renameatx_np(
                libc::AT_FDCWD,
                from.as_ptr(),
                libc::AT_FDCWD,
                to.as_ptr(),
                libc::RENAME_EXCL,
            )
        };
        #[cfg(target_os = "linux")]
        let result = unsafe {
            libc::renameat2(
                libc::AT_FDCWD,
                from.as_ptr(),
                libc::AT_FDCWD,
                to.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        compile_error!(
            "Snapshot publication needs a tested no-replace rename primitive on this OS"
        );
        if result != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        self.path = None;
        File::open(
            destination
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )?
        .sync_all()?;
        Ok(())
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        if let Some(path) = &self.path {
            let _ = fs::remove_dir_all(path);
        }
    }
}

fn references(path: &Path) -> Result<BTreeSet<String>> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.pragma_update(None, "trusted_schema", false)?;
    ensure!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? == "ok",
        "snapshot database integrity failure"
    );
    ensure!(
        db.prepare("PRAGMA foreign_key_check")?
            .query([])?
            .next()?
            .is_none(),
        "snapshot foreign key failure"
    );
    let tables: BTreeSet<String> = db
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let expected: BTreeSet<String> = [
        "principals",
        "mailboxes",
        "folders",
        "messages",
        "submissions",
        "storage_configuration",
        "submission_replies",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let mut current = expected.clone();
    current.insert("subscriptions".into());
    let mut dav = current.clone();
    dav.extend(
        [
            "dav_collections",
            "dav_grants",
            "dav_objects",
            "dav_changes",
        ]
        .into_iter()
        .map(String::from),
    );
    let mut schema_tables = tables.clone();
    schema_tables.remove("submission_recoveries");
    ensure!(
        schema_tables == expected || schema_tables == current || schema_tables == dav,
        "snapshot schema version not supported"
    );
    ensure!(
        db.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type IN ('trigger','view')",
            [],
            |r| r.get::<_, i64>(0)
        )? == 0,
        "snapshot executable schema rejected"
    );
    let hashes: BTreeSet<String> = db
        .prepare(if tables.contains("dav_objects") { "SELECT blob_hash FROM messages UNION SELECT blob_hash FROM submissions UNION SELECT blob_hash FROM dav_objects" } else { "SELECT blob_hash FROM messages UNION SELECT blob_hash FROM submissions" })?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    ensure!(
        hashes.len() <= MAX_OBJECTS,
        "snapshot object count exceeds development limit"
    );
    for hash in &hashes {
        validate(hash, None)?;
    }
    Ok(hashes)
}
fn entries(path: &Path) -> Result<BTreeSet<String>> {
    directory(path)?;
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(path)? {
        names.insert(
            entry?
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("invalid snapshot filename"))?,
        );
        ensure!(
            names.len() <= MAX_OBJECTS,
            "snapshot directory exceeds limit"
        );
    }
    Ok(names)
}
fn verified_manifest(path: &Path) -> Result<Manifest> {
    ensure!(
        entries(path)?
            == BTreeSet::from([
                "manifest.json".into(),
                "metadata.sqlite".into(),
                "blobs".into()
            ]),
        "unexpected or missing snapshot entries"
    );
    let manifest: Manifest =
        serde_json::from_slice(&read_limited(&path.join("manifest.json"), MAX_MANIFEST)?)
            .map_err(|_| anyhow::anyhow!("invalid snapshot manifest"))?;
    ensure!(
        manifest.version == 1 && manifest.objects.len() <= MAX_OBJECTS,
        "unsupported snapshot version or object count"
    );
    validate(&manifest.metadata_hash, None)?;
    ensure!(
        fingerprint(&path.join("metadata.sqlite"), MAX_DATABASE)?
            == (manifest.metadata_hash.clone(), manifest.metadata_size),
        "snapshot metadata checksum mismatch"
    );
    let expected = references(&path.join("metadata.sqlite"))?;
    let supplied: BTreeSet<String> = manifest.objects.iter().map(|o| o.hash.clone()).collect();
    ensure!(
        supplied.len() == manifest.objects.len()
            && expected == supplied
            && entries(&path.join("blobs"))? == supplied,
        "snapshot references do not match manifest/files"
    );
    for object in &manifest.objects {
        validate(&object.hash, None)?;
        ensure!(
            fingerprint(&path.join("blobs").join(&object.hash), MAX_BLOB as u64)?
                == (object.hash.clone(), object.size),
            "snapshot object checksum mismatch"
        );
    }
    Ok(manifest)
}
pub fn verify(path: &Path) -> Result<usize> {
    Ok(verified_manifest(path)?.objects.len())
}
pub fn create(store: &Store, destination: &Path) -> Result<usize> {
    let staging = Staging::new(destination)?;
    let root = staging.path();
    private_dir(&root.join("blobs"))?;
    store.snapshot_metadata(&root.join("metadata.sqlite"))?;
    let hashes = references(&root.join("metadata.sqlite"))?;
    let mut objects = Vec::new();
    for hash in hashes {
        let bytes = store.read_blob(&hash)?;
        write_new(&root.join("blobs").join(&hash), &bytes)?;
        objects.push(Object {
            hash,
            size: bytes.len() as u64,
        });
    }
    let (metadata_hash, metadata_size) = fingerprint(&root.join("metadata.sqlite"), MAX_DATABASE)?;
    let manifest = Manifest {
        version: 1,
        metadata_hash,
        metadata_size,
        objects,
    };
    write_new(
        &root.join("manifest.json"),
        &serde_json::to_vec_pretty(&manifest)?,
    )?;
    File::open(root.join("metadata.sqlite"))?.sync_all()?;
    File::open(root.join("blobs"))?.sync_all()?;
    verified_manifest(root)?;
    let count = manifest.objects.len();
    staging.publish(destination)?;
    Ok(count)
}
pub fn restore_filesystem(source: &Path, destination: &Path) -> Result<usize> {
    let manifest = verified_manifest(source)?;
    let staging = Staging::new(destination)?;
    let root = staging.path();
    private_dir(&root.join("blobs"))?;
    copy_verified(
        &source.join("metadata.sqlite"),
        &root.join("metadata.sqlite"),
        &manifest.metadata_hash,
        manifest.metadata_size,
        MAX_DATABASE,
    )?;
    for object in &manifest.objects {
        copy_verified(
            &source.join("blobs").join(&object.hash),
            &root.join("blobs").join(&object.hash),
            &object.hash,
            object.size,
            MAX_BLOB as u64,
        )?;
    }
    let db = Connection::open(root.join("metadata.sqlite"))?;
    db.execute(
        "UPDATE storage_configuration SET backend_identity='filesystem-v1' WHERE singleton=1",
        [],
    )?;
    db.close().map_err(|(_, e)| e)?;
    File::open(root.join("metadata.sqlite"))?.sync_all()?;
    write_new(
        &root.join("RESTORE-RECEIPT.json"),
        &serde_json::to_vec_pretty(
            &serde_json::json!({"format":1,"source_metadata_sha256":manifest.metadata_hash,"target_backend":"filesystem-v1"}),
        )?,
    )?;
    File::open(root.join("blobs"))?.sync_all()?;
    // Verify restored references again; backend conversion is explicit and destination-only.
    ensure!(
        references(&root.join("metadata.sqlite"))?.len() == manifest.objects.len(),
        "restored references changed"
    );
    let count = manifest.objects.len();
    staging.publish(destination)?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    fn seeded(path: &Path) -> Result<Store> {
        let store = Store::open(path)?;
        let p = store.create_account("backup@engine.test", "synthetic-backup-password")?;
        store.append(
            &p,
            "INBOX",
            b"Subject: preserved\r\n\r\noriginal\r\n",
            BTreeSet::from(["\\Flagged".into()]),
            None,
        )?;
        let receipt = store.capture(
            &p,
            &p.login,
            &["target@engine.test".into()],
            b"Subject: captured\r\n\r\nsubmission\r\n",
            "backup-session",
        )?;
        store.record_submission_reply(&receipt, true)?;
        Ok(store)
    }
    #[test]
    fn complete_snapshot_restores_bytes_identity_flags_and_receipts() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = seeded(&temp.path().join("source"))?;
        source.put_blob(b"unreferenced retained orphan")?;
        let backup = temp.path().join("backup");
        assert_eq!(create(&source, &backup)?, 2);
        assert_eq!(verify(&backup)?, 2);
        let original = fingerprint(&backup.join("metadata.sqlite"), MAX_DATABASE)?;
        let destination = temp.path().join("restored");
        assert_eq!(restore_filesystem(&backup, &destination)?, 2);
        let restored = Store::open(&destination)?;
        let p = restored
            .authenticate("backup@engine.test", b"synthetic-backup-password")?
            .unwrap();
        let f = restored.folder(&p, "INBOX")?;
        let m = restored.messages(&p, &f)?;
        assert_eq!(m.len(), 1);
        assert!(m[0].flags.contains("\\Flagged"));
        assert_eq!(m[0].uid, 1);
        assert_eq!(
            restored.read_blob(&m[0].hash)?,
            b"Subject: preserved\r\n\r\noriginal\r\n"
        );
        assert_eq!(restored.captured_count()?, 1);
        let original_p = source
            .authenticate(&p.login, b"synthetic-backup-password")?
            .unwrap();
        assert_eq!(source.folder(&original_p, "INBOX")?.validity, f.validity);
        assert_eq!(source.folder(&original_p, "INBOX")?.next, f.next);
        assert_eq!(
            fingerprint(&backup.join("metadata.sqlite"), MAX_DATABASE)?,
            original
        );
        let db = Connection::open_with_flags(
            destination.join("metadata.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        assert_eq!(
            db.query_row("SELECT reply_state FROM submission_replies", [], |r| r
                .get::<_, String>(
                0
            ))?,
            "written"
        );
        Ok(())
    }
    #[test]
    fn corrupted_missing_symlink_and_existing_targets_are_rejected() -> Result<()> {
        for kind in ["corrupt", "missing", "symlink", "database"] {
            let temp = tempfile::tempdir()?;
            let source = seeded(&temp.path().join("source"))?;
            let backup = temp.path().join("backup");
            create(&source, &backup)?;
            let manifest = verified_manifest(&backup)?;
            let object = backup.join("blobs").join(&manifest.objects[0].hash);
            match kind {
                "corrupt" => fs::write(&object, b"changed")?,
                "missing" => fs::remove_file(&object)?,
                "symlink" => {
                    fs::remove_file(&object)?;
                    symlink(
                        temp.path()
                            .join("source/blobs")
                            .join(&manifest.objects[0].hash),
                        &object,
                    )?;
                }
                "database" => fs::write(backup.join("metadata.sqlite"), b"invalid database")?,
                _ => unreachable!(),
            }
            let destination = temp.path().join("must-not-exist");
            assert!(restore_filesystem(&backup, &destination).is_err());
            assert!(!destination.exists());
            assert_eq!(source.captured_count()?, 1);
        }
        let temp = tempfile::tempdir()?;
        let source = seeded(&temp.path().join("source"))?;
        let backup = temp.path().join("backup");
        create(&source, &backup)?;
        let existing = temp.path().join("existing");
        private_dir(&existing)?;
        write_new(&existing.join("keep"), b"preserved")?;
        assert!(restore_filesystem(&backup, &existing).is_err());
        assert!(create(&source, &existing).is_err());
        assert_eq!(fs::read(existing.join("keep"))?, b"preserved");
        Ok(())
    }
    #[test]
    fn publication_rejects_even_a_racing_empty_destination() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let destination = temp.path().join("destination");
        let staging = Staging::new(&destination)?;
        write_new(&staging.path().join("owned"), b"new snapshot")?;
        private_dir(&destination)?;
        assert!(staging.publish(&destination).is_err());
        assert!(destination.exists());
        assert!(!destination.join("owned").exists());
        assert_eq!(fs::read_dir(temp.path())?.count(), 1);
        Ok(())
    }
}
