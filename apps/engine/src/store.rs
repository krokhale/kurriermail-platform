use anyhow::{Context, Result, ensure};
use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
};
use chrono::Utc;
use rand::rngs::OsRng;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::sync::{Semaphore, broadcast};
use uuid::Uuid;

pub use crate::blob::MAX_BLOB as MAX_MESSAGE;
#[derive(Clone, Debug)]
pub struct Principal {
    pub id: String,
    pub login: String,
    pub mailbox: String,
}
#[derive(Clone, Debug)]
pub struct Folder {
    pub id: i64,
    pub name: String,
    pub validity: u32,
    pub next: u32,
    pub subscribed: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub uid: u32,
    pub hash: String,
    pub size: usize,
    pub date: String,
    pub flags: BTreeSet<String>,
    pub recent: bool,
}
pub struct Store {
    auth_gate: Mutex<()>,
    pub(crate) db: Mutex<Connection>,
    blobs: Box<dyn crate::blob::BlobStorage>,
    object_slots: Arc<Semaphore>,
    pub events: broadcast::Sender<i64>,
}

fn private_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}
fn canonical(name: &str) -> String {
    if name.eq_ignore_ascii_case("INBOX") {
        "INBOX".into()
    } else {
        name.into()
    }
}
fn folder_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Folder> {
    Ok(Folder {
        id: row.get(0)?,
        name: row.get(1)?,
        validity: row.get(2)?,
        next: row.get(3)?,
        subscribed: row.get(4)?,
    })
}
fn message_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Message> {
    let flags: String = row.get(6)?;
    let parsed = serde_json::from_str(&flags).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Message {
        id: row.get(0)?,
        uid: row.get(1)?,
        hash: row.get(2)?,
        size: row.get::<_, i64>(3)? as usize,
        date: row.get(4)?,
        flags: parsed,
        recent: row.get(7)?,
    })
}
pub(crate) fn check_folder(db: &Connection, p: &Principal, f: &Folder) -> Result<()> {
    ensure!(
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM principals WHERE id=?1 AND active=1)",
            [&p.id],
            |r| r.get::<_, bool>(0)
        )?,
        "principal revoked"
    );
    ensure!(
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM folders WHERE id=?1 AND mailbox=?2 AND validity=?3)",
            params![f.id, p.mailbox, f.validity],
            |r| r.get::<_, bool>(0)
        )?,
        "mailbox identity changed; select again"
    );
    Ok(())
}
impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        Self::open_backend(
            root,
            Box::new(crate::blob::FileBlobs::new(root.join("blobs"))?),
        )
    }
    pub fn open_configured(root: &Path) -> Result<Self> {
        Self::open_backend(root, crate::blob::configured(root)?)
    }
    pub fn open_backend(root: &Path, blobs: Box<dyn crate::blob::BlobStorage>) -> Result<Self> {
        private_dir(root)?;
        let db = Connection::open(root.join("metadata.sqlite"))?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS principals(id TEXT PRIMARY KEY, login TEXT NOT NULL UNIQUE, password_hash TEXT NOT NULL, active INTEGER NOT NULL DEFAULT 1);
            CREATE TABLE IF NOT EXISTS mailboxes(id TEXT PRIMARY KEY, owner TEXT NOT NULL UNIQUE REFERENCES principals(id), name TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS folders(id INTEGER PRIMARY KEY, mailbox TEXT NOT NULL REFERENCES mailboxes(id), name TEXT NOT NULL, validity INTEGER NOT NULL CHECK(validity BETWEEN 1 AND 4294967295), next_uid INTEGER NOT NULL DEFAULT 1 CHECK(next_uid BETWEEN 1 AND 4294967295), subscribed INTEGER NOT NULL DEFAULT 1, UNIQUE(mailbox,name));
            CREATE TABLE IF NOT EXISTS messages(id TEXT PRIMARY KEY, folder INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE, uid INTEGER NOT NULL CHECK(uid BETWEEN 1 AND 4294967295), blob_hash TEXT NOT NULL, size INTEGER NOT NULL CHECK(size>=0), internal_date TEXT NOT NULL, flags TEXT NOT NULL, recent INTEGER NOT NULL DEFAULT 1, UNIQUE(folder,uid));
            CREATE TABLE IF NOT EXISTS submissions(id TEXT PRIMARY KEY, principal TEXT NOT NULL REFERENCES principals(id), sender TEXT NOT NULL, recipients TEXT NOT NULL, blob_hash TEXT NOT NULL, state TEXT NOT NULL CHECK(state='captured'), created TEXT NOT NULL);")?;
        let has_recent: bool = {
            let mut q = db.prepare("PRAGMA table_info(messages)")?;
            q.query_map([], |r| r.get::<_, String>(1))?
                .collect::<rusqlite::Result<Vec<_>>>()?
                .iter()
                .any(|n| n == "recent")
        };
        if !has_recent {
            db.execute_batch("ALTER TABLE messages ADD COLUMN recent INTEGER NOT NULL DEFAULT 1;")?;
        }
        fs::set_permissions(
            root.join("metadata.sqlite"),
            fs::Permissions::from_mode(0o600),
        )?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS storage_configuration(singleton INTEGER PRIMARY KEY CHECK(singleton=1), backend_identity TEXT NOT NULL);")?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS submission_replies(submission TEXT PRIMARY KEY REFERENCES submissions(id), session TEXT NOT NULL, reply_state TEXT NOT NULL CHECK(reply_state IN ('pending','written','uncertain')));")?;
        let has_subscriptions: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='subscriptions')", [], |r| r.get(0))?;
        if !has_subscriptions {
            db.execute_batch("BEGIN IMMEDIATE; CREATE TABLE subscriptions(mailbox TEXT NOT NULL REFERENCES mailboxes(id), name TEXT NOT NULL, PRIMARY KEY(mailbox,name)); INSERT INTO subscriptions SELECT mailbox,name FROM folders WHERE subscribed=1; COMMIT;")?;
        }
        crate::dav_store::init(&db)?;
        crate::recovery::init(&db)?;
        let identity = blobs.identity();
        let previous: Option<String> = db
            .query_row(
                "SELECT backend_identity FROM storage_configuration WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(previous) = previous {
            ensure!(
                previous == identity,
                "blob backend does not match existing metadata; explicit migration required"
            );
        } else {
            let count: i64 = db.query_row(
                "SELECT (SELECT count(*) FROM messages)+(SELECT count(*) FROM submissions)",
                [],
                |r| r.get(0),
            )?;
            ensure!(
                count == 0 || identity == "filesystem-v1",
                "legacy filesystem metadata cannot silently switch storage"
            );
            db.execute(
                "INSERT INTO storage_configuration(singleton,backend_identity) VALUES(1,?1)",
                [identity],
            )?;
        }
        let (events, _) = broadcast::channel(256);
        Ok(Self {
            auth_gate: Mutex::new(()),
            db: Mutex::new(db),
            blobs,
            object_slots: Arc::new(Semaphore::new(4)),
            events,
        })
    }
    /// Bound running blocking object operations. A cancelled waiter cannot release
    /// a running operation's permit early; commit/reply uncertainty remains explicit.
    pub async fn object_io<T, F>(self: &Arc<Self>, operation: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(Arc<Store>) -> Result<T> + Send + 'static,
    {
        let permit = self.object_slots.clone().acquire_owned().await?;
        let store = self.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            operation(store)
        })
        .await?
    }
    pub fn snapshot_metadata(&self, destination: &Path) -> Result<()> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        db.backup(rusqlite::MAIN_DB, destination, None)?;
        let snapshot = Connection::open(destination)?;
        snapshot.pragma_update(None, "journal_mode", "DELETE")?;
        snapshot.close().map_err(|(_, e)| e)?;
        fs::set_permissions(destination, fs::Permissions::from_mode(0o600))?;
        Ok(())
    }
    pub fn create_account(&self, login: &str, password: &str) -> Result<Principal> {
        let login = login.trim().to_ascii_lowercase();
        ensure!(
            login.ends_with(".test")
                && login.contains('@')
                && login.is_ascii()
                && !login.bytes().any(|b| b <= 32 || b >= 127),
            "only synthetic .test accounts are permitted"
        );
        ensure!(
            password.len() >= 16 && password.len() <= 256,
            "password must contain 16..256 bytes"
        );
        let hash = Argon2::default()
            .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
            .map_err(|_| anyhow::anyhow!("password hashing failed"))?
            .to_string();
        let p = Principal {
            id: Uuid::new_v4().to_string(),
            login,
            mailbox: Uuid::new_v4().to_string(),
        };
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO principals(id,login,password_hash) VALUES(?1,?2,?3)",
            params![p.id, p.login, hash],
        )?;
        tx.execute(
            "INSERT INTO mailboxes(id,owner,name) VALUES(?1,?2,?3)",
            params![p.mailbox, p.id, "Synthetic mailbox"],
        )?;
        for name in ["INBOX", "Drafts", "Sent", "Trash", "Junk"] {
            tx.execute(
                "INSERT INTO folders(mailbox,name,validity) VALUES(?1,?2,?3)",
                params![p.mailbox, name, rand::random::<u32>().max(1)],
            )?;
        }
        tx.execute("INSERT INTO subscriptions(mailbox,name) SELECT mailbox,name FROM folders WHERE mailbox=?1", [&p.mailbox])?;
        tx.commit()?;
        Ok(p)
    }
    pub fn authenticate(&self, login: &str, password: &[u8]) -> Result<Option<Principal>> {
        let _auth = self
            .auth_gate
            .lock()
            .map_err(|_| anyhow::anyhow!("authentication unavailable"))?;
        let record: Option<(String, String, String, String)> = {
            let db = self
                .db
                .lock()
                .map_err(|_| anyhow::anyhow!("store unavailable"))?;
            db.query_row("SELECT p.id,p.login,m.id,p.password_hash FROM principals p JOIN mailboxes m ON m.owner=p.id WHERE p.login=?1 AND p.active=1",[login.to_ascii_lowercase()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?
        };
        let Some((id, login, mailbox, hash)) = record else {
            return Ok(None);
        };
        let parsed =
            PasswordHash::new(&hash).map_err(|_| anyhow::anyhow!("invalid credential record"))?;
        if Argon2::default().verify_password(password, &parsed).is_ok() {
            Ok(Some(Principal { id, login, mailbox }))
        } else {
            Ok(None)
        }
    }
    pub fn folder(&self, p: &Principal, name: &str) -> Result<Folder> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        db.query_row(
            "SELECT id,name,validity,next_uid,subscribed FROM folders WHERE mailbox=?1 AND name=?2",
            params![p.mailbox, canonical(name)],
            folder_row,
        )
        .optional()?
        .context("folder not found")
    }
    pub fn folders(&self, p: &Principal) -> Result<Vec<Folder>> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        let mut q=db.prepare("SELECT id,name,validity,next_uid,subscribed FROM folders WHERE mailbox=?1 ORDER BY name")?;
        Ok(q.query_map([&p.mailbox], folder_row)?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn create_folder(&self, p: &Principal, name: &str) -> Result<()> {
        let name = name.strip_suffix('/').unwrap_or(name);
        crate::mailbox::validate(name)?;
        let name = canonical(name);
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM folders WHERE mailbox=?1 AND name=?2)",
                params![p.mailbox, name],
                |r| r.get::<_, bool>(0)
            )?,
            "mailbox exists"
        );
        for component in crate::mailbox::ancestors(&name).chain(std::iter::once(name.as_str())) {
            let created = tx.execute(
                "INSERT OR IGNORE INTO folders(mailbox,name,validity) VALUES(?1,?2,?3)",
                params![p.mailbox, component, rand::random::<u32>().max(1)],
            )?;
            if created > 0 {
                tx.execute(
                    "INSERT OR IGNORE INTO subscriptions(mailbox,name) VALUES(?1,?2)",
                    params![p.mailbox, component],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn delete_folder(&self, p: &Principal, name: &str) -> Result<()> {
        ensure!(!name.eq_ignore_ascii_case("INBOX"), "cannot delete INBOX");
        let f = self.folder(p, name)?;
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        check_folder(&db, p, &f)?;
        db.execute(
            "DELETE FROM folders WHERE id=?1 AND mailbox=?2",
            params![f.id, p.mailbox],
        )?;
        let _ = self.events.send(f.id);
        Ok(())
    }
    pub fn rename_folder(&self, p: &Principal, from: &str, to: &str) -> Result<()> {
        crate::mailbox::validate(to)?;
        let from = canonical(from);
        let to = canonical(to);
        ensure!(
            to != "INBOX" && from != to && !to.starts_with(&format!("{from}/")),
            "invalid rename destination"
        );
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let rows = {
            let mut q = tx.prepare("SELECT id,name FROM folders WHERE mailbox=?1")?;
            q.query_map([&p.mailbox], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let inbox = from == "INBOX";
        let moving: Vec<_> = rows
            .iter()
            .filter(|(_, name)| name == &from || (!inbox && name.starts_with(&format!("{from}/"))))
            .collect();
        ensure!(!moving.is_empty(), "mailbox not found");
        for (_, name) in &moving {
            let target = format!("{to}{}", &name[from.len()..]);
            ensure!(
                !rows.iter().any(|(_, n)| n == &target)
                    && !rows
                        .iter()
                        .any(|(_, n)| n.starts_with(&format!("{target}/"))),
                "destination exists"
            );
        }
        for (id, name) in &moving {
            tx.execute(
                "UPDATE folders SET name=?1 WHERE id=?2",
                params![format!("{to}{}", &name[from.len()..]), id],
            )?;
        }
        if inbox {
            tx.execute(
                "INSERT INTO folders(mailbox,name,validity) VALUES(?1,'INBOX',?2)",
                params![p.mailbox, rand::random::<u32>().max(1)],
            )?;
        }
        // Subscriptions name resources, and must not disappear on rename/delete.
        tx.commit()?;
        for (id, _) in moving {
            let _ = self.events.send(*id);
        }
        Ok(())
    }
    pub fn subscriptions(&self, p: &Principal) -> Result<Vec<String>> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        let mut q = db.prepare("SELECT name FROM subscriptions WHERE mailbox=?1 ORDER BY name")?;
        Ok(q.query_map([&p.mailbox], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn subscribe(&self, p: &Principal, name: &str, value: bool) -> Result<()> {
        crate::mailbox::validate(name)?;
        let name = canonical(name);
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if value {
            tx.execute(
                "INSERT OR IGNORE INTO subscriptions(mailbox,name) VALUES(?1,?2)",
                params![p.mailbox, name],
            )?;
        } else {
            tx.execute(
                "DELETE FROM subscriptions WHERE mailbox=?1 AND name=?2",
                params![p.mailbox, name],
            )?;
        }
        tx.execute(
            "UPDATE folders SET subscribed=?1 WHERE mailbox=?2 AND name=?3",
            params![value, p.mailbox, name],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn folder_is_current(&self, p: &Principal, f: &Folder) -> Result<bool> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM folders WHERE id=?1 AND mailbox=?2 AND validity=?3)",
            params![f.id, p.mailbox, f.validity],
            |r| r.get(0),
        )?)
    }
    pub fn messages(&self, p: &Principal, folder: &Folder) -> Result<Vec<Message>> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        check_folder(&db, p, folder)?;
        let mut q=db.prepare("SELECT m.id,m.uid,m.blob_hash,m.size,m.internal_date,m.folder,m.flags,m.recent FROM messages m JOIN folders f ON f.id=m.folder WHERE m.folder=?1 AND f.mailbox=?2 ORDER BY m.uid")?;
        Ok(q.query_map(params![folder.id, p.mailbox], message_row)?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn claim_recent(&self, p: &Principal, f: &Folder) -> Result<BTreeSet<u32>> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_folder(&tx, p, f)?;

        let uids = {
            let mut q=tx.prepare("SELECT m.uid FROM messages m JOIN folders f ON f.id=m.folder WHERE m.folder=?1 AND f.mailbox=?2 AND m.recent=1")?;
            q.query_map(params![f.id, p.mailbox], |r| r.get::<_, u32>(0))?
                .collect::<rusqlite::Result<BTreeSet<_>>>()?
        };
        tx.execute("UPDATE messages SET recent=0 WHERE folder=?1 AND folder IN(SELECT id FROM folders WHERE mailbox=?2)",params![f.id,p.mailbox])?;
        tx.commit()?;
        Ok(uids)
    }
    pub fn put_blob(&self, bytes: &[u8]) -> Result<String> {
        ensure!(
            bytes.len() <= MAX_MESSAGE,
            "message exceeds prototype size limit"
        );
        let hash = format!("{:x}", Sha256::digest(bytes));
        self.blobs.put(&hash, bytes)?;
        let saved = self
            .blobs
            .load(&hash)?
            .context("stored blob unavailable before metadata commit")?;
        ensure!(saved == bytes, "stored blob does not match original bytes");
        Ok(hash)
    }
    pub fn read_blob(&self, hash: &str) -> Result<Vec<u8>> {
        crate::blob::validate(hash, None)?;
        self.blobs.load(hash)?.context("message blob is missing")
    }
    pub fn append(
        &self,
        p: &Principal,
        folder: &str,
        bytes: &[u8],
        flags: BTreeSet<String>,
        date: Option<String>,
    ) -> Result<(u32, u32)> {
        let f = self.folder(p, folder)?;
        let hash = self.put_blob(bytes)?;
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_folder(&tx, p, &f)?;

        let uid: u32 = tx.query_row(
            "SELECT next_uid FROM folders WHERE id=?1 AND mailbox=?2",
            params![f.id, p.mailbox],
            |r| r.get(0),
        )?;
        ensure!(uid < u32::MAX, "UID space exhausted");
        tx.execute("INSERT INTO messages(id,folder,uid,blob_hash,size,internal_date,flags) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![Uuid::new_v4().to_string(),f.id,uid,hash,bytes.len() as i64,date.unwrap_or_else(||Utc::now().to_rfc3339()),serde_json::to_string(&flags)?])?;
        tx.execute("UPDATE folders SET next_uid=next_uid+1 WHERE id=?1", [f.id])?;
        tx.commit()?;
        let _ = self.events.send(f.id);
        Ok((f.validity, uid))
    }
    pub fn update_flags(
        &self,
        p: &Principal,
        f: &Folder,
        uid: u32,
        updates: &BTreeSet<String>,
        mode: &str,
    ) -> Result<BTreeSet<String>> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_folder(&tx, p, f)?;

        let old:String=tx.query_row("SELECT flags FROM messages WHERE folder=?1 AND uid=?2 AND folder IN(SELECT id FROM folders WHERE mailbox=?3)",params![f.id,uid,p.mailbox],|r|r.get(0))?;
        let mut flags: BTreeSet<String> = serde_json::from_str(&old)?;
        match mode {
            "replace" => flags = updates.clone(),
            "add" => {
                for flag in updates {
                    if !flags.iter().any(|f| f.eq_ignore_ascii_case(flag)) {
                        flags.insert(flag.clone());
                    }
                }
            }
            "remove" => flags.retain(|f| !updates.iter().any(|u| u.eq_ignore_ascii_case(f))),
            _ => anyhow::bail!("invalid flag operation"),
        }
        tx.execute(
            "UPDATE messages SET flags=?1 WHERE folder=?2 AND uid=?3",
            params![serde_json::to_string(&flags)?, f.id, uid],
        )?;
        tx.commit()?;
        let _ = self.events.send(f.id);
        Ok(flags)
    }
    pub fn set_flags(
        &self,
        p: &Principal,
        f: &Folder,
        uid: u32,
        flags: &BTreeSet<String>,
    ) -> Result<()> {
        self.update_flags(p, f, uid, flags, "replace")?;
        Ok(())
    }
    pub fn expunge(&self, p: &Principal, f: &Folder) -> Result<()> {
        self.expunge_uids(p, f, None)
    }
    pub fn expunge_uids(&self, p: &Principal, f: &Folder, uids: Option<&[u32]>) -> Result<()> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_folder(&tx, p, f)?;

        let messages = {
            let mut q=tx.prepare("SELECT m.id,m.uid,m.blob_hash,m.size,m.internal_date,m.folder,m.flags,m.recent FROM messages m JOIN folders f ON f.id=m.folder WHERE m.folder=?1 AND f.mailbox=?2 ORDER BY m.uid")?;
            q.query_map(params![f.id, p.mailbox], message_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for m in messages {
            if m.flags.contains("\\Deleted") && uids.is_none_or(|uids| uids.contains(&m.uid)) {
                tx.execute("DELETE FROM messages WHERE folder=?1 AND uid=?2 AND folder IN(SELECT id FROM folders WHERE mailbox=?3)",params![f.id,m.uid,p.mailbox])?;
            }
        }
        tx.commit()?;
        let _ = self.events.send(f.id);
        Ok(())
    }
    pub fn copy_move(
        &self,
        p: &Principal,
        source: &Folder,
        uids: &[u32],
        dest: &str,
        moving: bool,
    ) -> Result<(u32, Vec<(u32, u32)>)> {
        let destination = self.folder(p, dest)?;
        ensure!(
            !moving || source.id != destination.id,
            "same-folder move rejected"
        );
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_folder(&tx, p, source)?;
        check_folder(&tx, p, &destination)?;

        let messages = {
            let mut q=tx.prepare("SELECT m.id,m.uid,m.blob_hash,m.size,m.internal_date,m.folder,m.flags,m.recent FROM messages m JOIN folders f ON f.id=m.folder WHERE m.folder=?1 AND f.mailbox=?2 ORDER BY m.uid")?;
            q.query_map(params![source.id, p.mailbox], message_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut next: u32 = tx.query_row(
            "SELECT next_uid FROM folders WHERE id=?1 AND mailbox=?2",
            params![destination.id, p.mailbox],
            |r| r.get(0),
        )?;
        let mut mapping = Vec::new();
        for m in messages.into_iter().filter(|m| uids.contains(&m.uid)) {
            ensure!(next < u32::MAX, "UID space exhausted");
            tx.execute("INSERT INTO messages(id,folder,uid,blob_hash,size,internal_date,flags) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![Uuid::new_v4().to_string(),destination.id,next,m.hash,m.size as i64,m.date,serde_json::to_string(&m.flags)?])?;
            mapping.push((m.uid, next));
            next += 1;
            if moving {
                tx.execute("DELETE FROM messages WHERE id=?1", [m.id])?;
            }
        }
        tx.execute(
            "UPDATE folders SET next_uid=?1 WHERE id=?2",
            params![next, destination.id],
        )?;
        tx.commit()?;
        let _ = self.events.send(source.id);
        let _ = self.events.send(destination.id);
        Ok((destination.validity, mapping))
    }
    pub fn capture(
        &self,
        p: &Principal,
        sender: &str,
        recipients: &[String],
        bytes: &[u8],
        session: &str,
    ) -> Result<String> {
        ensure!(
            sender.eq_ignore_ascii_case(&p.login),
            "sender not authorized"
        );
        ensure!(
            !recipients.is_empty() && recipients.len() <= 100,
            "invalid recipients"
        );
        let hash = self.put_blob(bytes)?;
        let id = Uuid::new_v4().to_string();
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM principals WHERE id=?1 AND active=1)",
                [&p.id],
                |r| r.get::<_, bool>(0)
            )?,
            "principal revoked"
        );
        tx.execute(
            "INSERT INTO submissions VALUES(?1,?2,?3,?4,?5,'captured',?6)",
            params![
                id,
                p.id,
                sender,
                serde_json::to_string(recipients)?,
                hash,
                Utc::now().to_rfc3339()
            ],
        )?;
        tx.execute(
            "INSERT INTO submission_replies VALUES(?1,?2,'pending')",
            params![id, session],
        )?;
        tx.commit()?;
        Ok(id)
    }
    /// Written means handed to this connection's TLS transport, not received by the client.
    /// Pending also covers a process crash between commit, write and journal update.
    pub fn record_submission_reply(&self, receipt: &str, written: bool) -> Result<()> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        ensure!(db.execute("UPDATE submission_replies SET reply_state=?1 WHERE submission=?2 AND reply_state='pending'", params![if written { "written" } else { "uncertain" }, receipt])? == 1, "receipt update rejected");
        Ok(())
    }
    pub fn captured_count(&self) -> Result<u32> {
        let db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        Ok(db.query_row("SELECT count(*) FROM submissions", [], |r| r.get(0))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test(flavor = "current_thread")]
    async fn object_work_is_bounded_even_when_a_waiter_is_cancelled() -> Result<()> {
        use std::sync::{
            Condvar,
            atomic::{AtomicUsize, Ordering},
        };
        let dir = tempfile::tempdir()?;
        let store = Arc::new(Store::open(dir.path())?);
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        struct ReleaseOnDrop(Arc<(Mutex<bool>, Condvar)>);
        impl Drop for ReleaseOnDrop {
            fn drop(&mut self) {
                *self.0.0.lock().unwrap() = true;
                self.0.1.notify_all();
            }
        }
        let _release_on_failure = ReleaseOnDrop(gate.clone());
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let (started, mut ready) = tokio::sync::mpsc::unbounded_channel();
        let mut tasks = Vec::new();
        for _ in 0..6 {
            let store = store.clone();
            let gate = gate.clone();
            let active = active.clone();
            let peak = peak.clone();
            let started = started.clone();
            tasks.push(tokio::spawn(async move {
                store
                    .object_io(move |_| {
                        let n = active.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(n, Ordering::SeqCst);
                        started.send(())?;
                        let (lock, condition) = &*gate;
                        let mut release = lock.lock().unwrap();
                        while !*release {
                            release = condition.wait(release).unwrap();
                        }
                        active.fetch_sub(1, Ordering::SeqCst);
                        Ok(())
                    })
                    .await
            }));
        }
        for _ in 0..4 {
            tokio::time::timeout(std::time::Duration::from_secs(2), ready.recv())
                .await?
                .unwrap();
        }
        tasks[0].abort();
        // The async runtime still advances while all four object workers block.
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(ready.try_recv().is_err());
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        for task in tasks {
            match task.await {
                Ok(result) => result?,
                Err(e) => assert!(e.is_cancelled()),
            }
        }
        assert!(peak.load(Ordering::SeqCst) <= 4);
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while active.load(Ordering::SeqCst) != 0 {
                tokio::task::yield_now().await;
            }
        })
        .await?;
        Ok(())
    }
    #[test]
    fn legacy_subscriptions_migrate_once_and_survive_reopen() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let p;
        {
            let store = Store::open(dir.path())?;
            p = store.create_account("subscription@example.test", "synthetic-long-password")?;
            store.subscribe(&p, "Drafts", false)?;
        }
        // Simulate the exact previous schema: subscriptions lived on folders.
        let db = Connection::open(dir.path().join("metadata.sqlite"))?;
        db.execute_batch("DROP TABLE subscriptions;")?;
        drop(db);
        {
            let store = Store::open(dir.path())?;
            assert!(!store.subscriptions(&p)?.contains(&"Drafts".into()));
            store.create_folder(&p, "Retired")?;
            store.delete_folder(&p, "Retired")?;
            assert!(store.subscriptions(&p)?.contains(&"Retired".into()));
            store.subscribe(&p, "Sent", false)?;
        }
        let store = Store::open(dir.path())?;
        assert!(!store.subscriptions(&p)?.contains(&"Sent".into()));
        assert!(store.subscriptions(&p)?.contains(&"Retired".into()));
        Ok(())
    }
    #[test]
    fn capture_receipts_preserve_unknown_reply_after_restart() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let p = store.create_account("receipt@engine.test", "synthetic-receipt-password")?;
        let receipt = store.capture(
            &p,
            &p.login,
            &["target@engine.test".into()],
            b"Subject: receipt\r\n\r\nbody\r\n",
            "synthetic-session",
        )?;
        drop(store);
        let store = Store::open(dir.path())?;
        assert_eq!(
            store.db.lock().unwrap().query_row(
                "SELECT reply_state FROM submission_replies WHERE submission=?1",
                [&receipt],
                |r| r.get::<_, String>(0)
            )?,
            "pending"
        );
        store.record_submission_reply(&receipt, false)?;
        assert!(store.record_submission_reply(&receipt, true).is_err());
        assert_eq!(store.captured_count()?, 1);
        assert_eq!(
            store.db.lock().unwrap().query_row(
                "SELECT reply_state FROM submission_replies WHERE submission=?1",
                [&receipt],
                |r| r.get::<_, String>(0)
            )?,
            "uncertain"
        );
        Ok(())
    }
    #[test]
    fn durable_bytes_uid_and_isolation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let s = Store::open(dir.path())?;
        let a = s.create_account("alice@engine.test", "synthetic-password-alice")?;
        let b = s.create_account("bob@engine.test", "synthetic-password-bob")?;
        let bytes = b"From: sender@example.test\r\nSubject: durable\r\n\r\n\x00exact bytes\r\n";
        let (validity, uid) = s.append(&a, "INBOX", bytes, BTreeSet::new(), None)?;
        assert_eq!(uid, 1);
        let f = s.folder(&a, "INBOX")?;
        assert!(s.messages(&b, &f).is_err());
        assert!(s.set_flags(&b, &f, 1, &BTreeSet::new()).is_err());
        drop(s);
        let s = Store::open(dir.path())?;
        let f = s.folder(&a, "INBOX")?;
        assert_eq!(f.validity, validity);
        let m = s.messages(&a, &f)?;
        assert_eq!(s.read_blob(&m[0].hash)?, bytes);
        s.set_flags(&a, &f, 1, &BTreeSet::from(["\\Deleted".into()]))?;
        s.expunge(&a, &f)?;
        assert!(s.messages(&a, &f)?.is_empty());
        assert_eq!(s.append(&a, "INBOX", bytes, BTreeSet::new(), None)?.1, 2);
        Ok(())
    }
    #[test]
    fn transactional_move_and_failure() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let s = Store::open(dir.path())?;
        let a = s.create_account("alice@engine.test", "synthetic-password-alice")?;
        s.append(
            &a,
            "INBOX",
            b"Subject: move\r\n\r\nbody",
            BTreeSet::new(),
            None,
        )?;
        let f = s.folder(&a, "INBOX")?;
        assert!(s.copy_move(&a, &f, &[1], "missing", true).is_err());
        assert_eq!(s.messages(&a, &f)?.len(), 1);
        s.copy_move(&a, &f, &[1], "Trash", true)?;
        assert!(s.messages(&a, &f)?.is_empty());
        assert_eq!(s.messages(&a, &s.folder(&a, "Trash")?)?.len(), 1);
        Ok(())
    }
    #[test]
    fn authentication_and_blob_corruption() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let s = Store::open(dir.path())?;
        s.create_account("alice@engine.test", "synthetic-password-alice")?;
        assert!(s.authenticate("alice@engine.test", b"wrong")?.is_none());
        assert!(
            s.authenticate("alice@engine.test", b"synthetic-password-alice")?
                .is_some()
        );
        assert!(s.read_blob("../../outside").is_err());
        let h = s.put_blob(b"original")?;
        fs::write(dir.path().join("blobs").join(&h), b"corrupt")?;
        assert!(s.read_blob(&h).is_err());
        Ok(())
    }
}
