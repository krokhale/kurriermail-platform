use anyhow::{Context, Result, ensure};
use s3::{Bucket, Region, creds::Credentials};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    net::IpAddr,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

pub const MAX_BLOB: usize = 16 * 1024 * 1024;
pub trait BlobStorage: Send + Sync {
    fn identity(&self) -> String;
    fn load(&self, hash: &str) -> Result<Option<Vec<u8>>>;
    fn put(&self, hash: &str, bytes: &[u8]) -> Result<()>;
}
pub fn validate(hash: &str, bytes: Option<&[u8]>) -> Result<()> {
    ensure!(
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid blob reference"
    );
    if let Some(bytes) = bytes {
        ensure!(
            bytes.len() <= MAX_BLOB && format!("{:x}", Sha256::digest(bytes)) == hash,
            "blob integrity failure"
        );
    }
    Ok(())
}
pub struct FileBlobs {
    root: PathBuf,
}
impl FileBlobs {
    pub fn new(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root)?;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        Ok(Self { root })
    }
}
impl BlobStorage for FileBlobs {
    fn identity(&self) -> String {
        "filesystem-v1".into()
    }
    fn load(&self, hash: &str) -> Result<Option<Vec<u8>>> {
        validate(hash, None)?;
        let file = match File::open(self.root.join(hash)) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let mut data = Vec::new();
        file.take(MAX_BLOB as u64 + 1).read_to_end(&mut data)?;
        validate(hash, Some(&data))?;
        Ok(Some(data))
    }
    fn put(&self, hash: &str, bytes: &[u8]) -> Result<()> {
        validate(hash, Some(bytes))?;
        if let Some(existing) = self.load(hash)? {
            ensure!(existing == bytes, "existing blob mismatch");
            return Ok(());
        }
        let tmp = self.root.join(format!(".{}.tmp", Uuid::new_v4()));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        match fs::hard_link(&tmp, self.root.join(hash)) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                return Err(e.into());
            }
        }
        fs::remove_file(tmp)?;
        File::open(&self.root)?.sync_all()?;
        Ok(())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct S3Profile {
    endpoint: String,
    bucket: String,
    region: String,
    prefix: String,
    access_key: String,
    secret_key: String,
}
pub struct S3Blobs {
    bucket: Box<Bucket>,
    prefix: String,
    identity: String,
}
struct LimitedBytes(Vec<u8>);
impl Write for LimitedBytes {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if self.0.len() + data.len() > MAX_BLOB {
            return Err(std::io::Error::other("object exceeds development limit"));
        }
        self.0.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl S3Blobs {
    pub fn from_private_profile(path: &Path) -> Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        ensure!(
            metadata.is_file()
                && metadata.permissions().mode() & 0o077 == 0
                && metadata.len() <= 65536,
            "S3 profile must be an owner-only regular file"
        );
        let profile: S3Profile = serde_json::from_slice(&fs::read(path)?)
            .map_err(|_| anyhow::anyhow!("invalid private S3 profile"))?;
        let url = url::Url::parse(&profile.endpoint)
            .map_err(|_| anyhow::anyhow!("invalid S3 endpoint"))?;
        let host = url.host_str().context("S3 endpoint needs a host")?;
        let local = host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        ensure!(
            local
                && matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && url.path() == "/",
            "prototype S3 endpoint must be plain loopback origin without credentials or path"
        );
        ensure!(
            (3..=63).contains(&profile.bucket.len())
                && profile.bucket.bytes().all(|b| b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || b == b'-'
                    || b == b'.'),
            "invalid S3 bucket name"
        );
        ensure!(
            !profile.prefix.is_empty()
                && profile.prefix.len() <= 128
                && !profile.prefix.starts_with('/')
                && !profile.prefix.split('/').any(|p| p == ".." || p.is_empty())
                && profile
                    .prefix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/_-.".contains(&b)),
            "invalid storage namespace"
        );
        ensure!(
            !profile.access_key.is_empty()
                && !profile.secret_key.is_empty()
                && !profile.region.is_empty(),
            "explicit local S3 credentials and region required"
        );
        let endpoint = url.as_str().trim_end_matches('/').to_owned();
        let identity = format!(
            "s3-v1:{:x}",
            Sha256::digest(format!(
                "{}\n{}\n{}\n{}",
                endpoint, profile.region, profile.bucket, profile.prefix
            ))
        );
        let credentials = Credentials::new(
            Some(&profile.access_key),
            Some(&profile.secret_key),
            None,
            None,
            None,
        )
        .map_err(|_| anyhow::anyhow!("explicit S3 credential setup failed"))?;
        s3::set_retries(0);
        let bucket = Bucket::new(
            &profile.bucket,
            Region::Custom {
                region: profile.region,
                endpoint,
            },
            credentials,
        )
        .map_err(|_| anyhow::anyhow!("S3 client setup failed"))?
        .with_path_style()
        .with_request_timeout(Duration::from_secs(5))
        .map_err(|_| anyhow::anyhow!("S3 timeout setup failed"))?;
        Ok(Self {
            bucket,
            prefix: profile.prefix,
            identity,
        })
    }
    fn key(&self, hash: &str) -> String {
        format!("{}/blobs/{hash}", self.prefix)
    }
}
impl BlobStorage for S3Blobs {
    fn identity(&self) -> String {
        self.identity.clone()
    }
    fn load(&self, hash: &str) -> Result<Option<Vec<u8>>> {
        validate(hash, None)?;
        let mut data = LimitedBytes(Vec::new());
        let status = self
            .bucket
            .get_object_to_writer(self.key(hash), &mut data)
            .map_err(|_| anyhow::anyhow!("S3 read request failed"))?;
        if status == 404 {
            return Ok(None);
        }
        ensure!(status == 200, "S3 read rejected");
        validate(hash, Some(&data.0))?;
        Ok(Some(data.0))
    }
    fn put(&self, hash: &str, bytes: &[u8]) -> Result<()> {
        validate(hash, Some(bytes))?;
        if let Some(existing) = self.load(hash)? {
            ensure!(existing == bytes, "existing object mismatch");
            return Ok(());
        }
        let response = self
            .bucket
            .put_object(self.key(hash), bytes)
            .map_err(|_| anyhow::anyhow!("S3 write request failed"))?;
        ensure!(
            (200..300).contains(&response.status_code()),
            "S3 write rejected"
        );
        Ok(())
    }
}
pub fn configured(root: &Path) -> Result<Box<dyn BlobStorage>> {
    match env::var("MAIL_ENGINE_BLOB_BACKEND")
        .as_deref()
        .unwrap_or("filesystem")
    {
        "filesystem" => Ok(Box::new(FileBlobs::new(root.join("blobs"))?)),
        "s3" => {
            let path = env::var_os("MAIL_ENGINE_S3_CONFIG")
                .context("MAIL_ENGINE_S3_CONFIG is required")?;
            Ok(Box::new(S3Blobs::from_private_profile(Path::new(&path))?))
        }
        _ => anyhow::bail!("unknown blob backend"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filesystem_adapter_checks_integrity_and_limits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let backend = FileBlobs::new(dir.path().join("blobs"))?;
        let bytes = b"exact immutable bytes";
        let hash = format!("{:x}", Sha256::digest(bytes));
        backend.put(&hash, bytes)?;
        assert_eq!(backend.load(&hash)?.unwrap(), bytes);
        backend.put(&hash, bytes)?;
        assert!(backend.load("../other").is_err());
        fs::write(dir.path().join("blobs").join(&hash), b"corrupt")?;
        assert!(backend.load(&hash).is_err());
        assert!(backend.put(&hash, bytes).is_err());
        Ok(())
    }
}
