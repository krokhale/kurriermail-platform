use crate::store::{Principal, Store};
use anyhow::{Result, bail};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Map, Value};
use std::fmt;
use uuid::Uuid;

#[derive(Debug)]
pub struct Failure(pub u16, pub &'static str);
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DAV operation rejected ({})", self.0)
    }
}
impl std::error::Error for Failure {}
pub fn reject(code: u16, tag: &'static str) -> anyhow::Error {
    Failure(code, tag).into()
}
pub fn require(ok: bool, code: u16, tag: &'static str) -> Result<()> {
    if !ok {
        bail!(Failure(code, tag));
    }
    Ok(())
}
#[derive(Clone, Debug)]
pub struct Collection {
    pub id: String,
    pub owner: String,
    pub kind: String,
    pub name: String,
    pub version: i64,
    pub props: Map<String, Value>,
    pub writable: bool,
    // Request-local URL view; never persisted or used for authorization.
    pub account_scope: bool,
}
impl Collection {
    pub fn href(&self) -> String {
        if self.account_scope {
            return format!("/dav/addressbook-accounts/{}/home/book/", self.id);
        }
        format!(
            "/dav/{}/{}/{}/",
            if self.kind == "calendar" {
                "calendars"
            } else {
                "addressbooks"
            },
            self.owner,
            self.id
        )
    }
    pub fn token(&self) -> String {
        format!("urn:mail-engine:sync:{}:{}", self.id, self.version)
    }
}
#[derive(Clone, Debug)]
pub struct Object {
    pub name: String,
    pub uid: String,
    pub hash: String,
    pub size: usize,
    pub updated: i64,
}
impl Object {
    pub fn etag(&self) -> String {
        format!("\"{}\"", self.hash)
    }
}
pub type SyncResult = (Collection, Vec<(String, Option<Object>)>);
pub fn none_match(header: &str, etag: &str) -> bool {
    header.trim() == "*"
        || header
            .split(',')
            .any(|v| v.trim().strip_prefix("W/").unwrap_or(v.trim()) == etag)
}
pub struct Condition {
    pub matches: Option<String>,
    pub none_matches: Option<String>,
}
impl Condition {
    pub fn check(&self, old: Option<&Object>) -> Result<()> {
        let etag = old.map(Object::etag);
        if let Some(h) = &self.matches {
            require(
                old.is_some()
                    && (h.trim() == "*" || h.split(',').any(|x| Some(x.trim()) == etag.as_deref())),
                412,
                "precondition-failed",
            )?;
        }
        if let Some(h) = &self.none_matches {
            require(
                old.is_none() || !none_match(h, etag.as_deref().unwrap_or("")),
                412,
                "precondition-failed",
            )?;
        }
        Ok(())
    }
}
fn legacy_key(key: &str) -> String {
    if let Some((ns, name)) = key.strip_prefix('{').and_then(|s| s.split_once('}')) {
        format!("{ns}{name}")
    } else {
        key.into()
    }
}
pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS dav_collections(id TEXT PRIMARY KEY,owner TEXT NOT NULL REFERENCES principals(id),kind TEXT NOT NULL CHECK(kind IN ('calendar','addressbook')),name TEXT NOT NULL,version INTEGER NOT NULL DEFAULT 0,props TEXT NOT NULL DEFAULT '{}');
 CREATE TABLE IF NOT EXISTS dav_grants(collection TEXT NOT NULL REFERENCES dav_collections(id) ON DELETE CASCADE,principal TEXT NOT NULL REFERENCES principals(id),writable INTEGER NOT NULL,props TEXT NOT NULL DEFAULT '{}',PRIMARY KEY(collection,principal));
 CREATE TABLE IF NOT EXISTS dav_objects(collection TEXT NOT NULL REFERENCES dav_collections(id) ON DELETE CASCADE,name TEXT NOT NULL,uid TEXT NOT NULL,blob_hash TEXT NOT NULL,size INTEGER NOT NULL,updated INTEGER NOT NULL,PRIMARY KEY(collection,name),UNIQUE(collection,uid));
 CREATE TABLE IF NOT EXISTS dav_changes(collection TEXT NOT NULL REFERENCES dav_collections(id) ON DELETE CASCADE,version INTEGER NOT NULL,name TEXT NOT NULL,deleted INTEGER NOT NULL,PRIMARY KEY(collection,version));")?;
    let has_props: bool = db
        .prepare("PRAGMA table_info(dav_grants)")?
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .iter()
        .any(|n| n == "props");
    if !has_props
        && let Err(error) = db.execute(
            "ALTER TABLE dav_grants ADD COLUMN props TEXT NOT NULL DEFAULT '{}'",
            [],
        )
    {
        // Another Store may have completed the same additive migration.
        let exists = db
            .prepare("PRAGMA table_info(dav_grants)")?
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|n| n == "props");
        if !exists {
            return Err(error.into());
        }
    }
    Ok(())
}
fn collection(db: &Connection, p: &Principal, id: &str, write: bool) -> Result<Collection> {
    let row=db.query_row("SELECT c.id,c.owner,c.kind,c.name,c.version,c.props,g.writable,g.props FROM dav_collections c JOIN dav_grants g ON g.collection=c.id JOIN principals p ON p.id=g.principal WHERE c.id=?1 AND p.id=?2 AND p.active=1",params![id,p.id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,i64>(4)?,r.get::<_,String>(5)?,r.get::<_,bool>(6)?,r.get::<_,String>(7)?))).optional()?.ok_or_else(||reject(404,"not-found"))?;
    require(!write || row.6, 403, "need-privileges")?;
    let mut props: Map<String, Value> = serde_json::from_str(&row.5)?;
    props.extend(serde_json::from_str::<Map<String, Value>>(&row.7)?);
    Ok(Collection {
        id: row.0,
        owner: row.1,
        kind: row.2,
        name: row.3,
        version: row.4,
        props,
        writable: row.6,
        account_scope: false,
    })
}
fn object(db: &Connection, id: &str, name: &str) -> Result<Option<Object>> {
    Ok(db.query_row("SELECT name,uid,blob_hash,size,updated FROM dav_objects WHERE collection=?1 AND name=?2",params![id,name],|r|Ok(Object{name:r.get(0)?,uid:r.get(1)?,hash:r.get(2)?,size:r.get::<_,i64>(3)? as usize,updated:r.get(4)?})).optional()?)
}
fn change(db: &Connection, id: &str, name: &str, deleted: bool) -> Result<()> {
    db.execute(
        "UPDATE dav_collections SET version=version+1 WHERE id=?1",
        [id],
    )?;
    db.execute("INSERT INTO dav_changes(collection,version,name,deleted) SELECT id,version,?2,?3 FROM dav_collections WHERE id=?1",params![id,name,deleted])?;
    Ok(())
}
impl Store {
    pub fn principal_active(&self, p: &Principal) -> Result<bool> {
        let db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM principals WHERE id=?1 AND active=1)",
            [&p.id],
            |r| r.get(0),
        )?)
    }
    pub fn disable_principal(&self, login: &str) -> Result<()> {
        let db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        require(
            db.execute("UPDATE principals SET active=0 WHERE login=?1", [login])? == 1,
            404,
            "not-found",
        )?;
        let _ = self.events.send(-1);
        Ok(())
    }
    pub fn dav_collection(&self, p: &Principal, id: &str, write: bool) -> Result<Collection> {
        let db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        collection(&db, p, id, write)
    }
    pub fn dav_collections(&self, p: &Principal, kind: &str) -> Result<Vec<Collection>> {
        let db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        let ids=db.prepare("SELECT c.id FROM dav_collections c JOIN dav_grants g ON g.collection=c.id WHERE g.principal=?1 AND c.kind=?2 ORDER BY (c.owner=?1) DESC,c.id")?.query_map(params![p.id,kind],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        ids.iter().map(|id| collection(&db, p, id, false)).collect()
    }
    pub fn dav_create(
        &self,
        p: &Principal,
        kind: &str,
        name: &str,
        id: Option<&str>,
        props: Map<String, Value>,
    ) -> Result<Collection> {
        require(
            ["calendar", "addressbook"].contains(&kind) && !name.is_empty() && name.len() <= 512,
            400,
            "invalid-collection",
        )?;
        let id = id
            .map(str::to_owned)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        require(
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            400,
            "invalid-collection",
        )?;
        let mut db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require(
            tx.query_row("SELECT active FROM principals WHERE id=?1", [&p.id], |r| {
                r.get::<_, bool>(0)
            })?,
            403,
            "need-privileges",
        )?;
        require(
            !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM dav_collections WHERE id=?1)",
                [&id],
                |r| r.get::<_, bool>(0),
            )?,
            405,
            "collection-exists",
        )?;
        tx.execute(
            "INSERT INTO dav_collections(id,owner,kind,name,props) VALUES(?1,?2,?3,?4,?5)",
            params![id, p.id, kind, name, serde_json::to_string(&props)?],
        )?;
        tx.execute(
            "INSERT INTO dav_grants(collection,principal,writable) VALUES(?1,?2,1)",
            params![id, p.id],
        )?;
        let c = collection(&tx, p, &id, false)?;
        tx.commit()?;
        Ok(c)
    }
    pub fn dav_defaults(&self, p: &Principal) -> Result<Vec<Collection>> {
        let mut result = Vec::new();
        for (kind, name) in [("calendar", "Calendar"), ("addressbook", "Contacts")] {
            let existing = self.dav_collections(p, kind)?;
            if existing.iter().all(|c| c.owner != p.id) {
                result.push(self.dav_create(p, kind, name, None, Map::new())?);
            } else {
                result.extend(existing);
            }
        }
        Ok(result)
    }
    pub fn dav_grant(&self, p: &Principal, id: &str, login: &str, mode: &str) -> Result<()> {
        require(
            ["read", "write", "revoke"].contains(&mode),
            400,
            "invalid-grant",
        )?;
        let mut db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let c = collection(&tx, p, id, true)?;
        require(c.owner == p.id, 403, "need-privileges")?;
        let target: String = tx
            .query_row("SELECT id FROM principals WHERE login=?1", [login], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| reject(404, "not-found"))?;
        require(target != c.owner, 409, "owner-grant-required")?;
        if mode == "revoke" {
            tx.execute(
                "DELETE FROM dav_grants WHERE collection=?1 AND principal=?2",
                params![id, target],
            )?;
        } else {
            tx.execute("INSERT INTO dav_grants(collection,principal,writable) VALUES(?1,?2,?3) ON CONFLICT(collection,principal) DO UPDATE SET writable=excluded.writable",params![id,target,mode=="write"])?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn dav_objects(&self, p: &Principal, id: &str) -> Result<(Collection, Vec<Object>)> {
        let db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        let c = collection(&db, p, id, false)?;
        let objects=db.prepare("SELECT name,uid,blob_hash,size,updated FROM dav_objects WHERE collection=?1 ORDER BY name")?.query_map([id],|r|Ok(Object{name:r.get(0)?,uid:r.get(1)?,hash:r.get(2)?,size:r.get::<_,i64>(3)? as usize,updated:r.get(4)?}))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((c, objects))
    }
    pub fn dav_get(&self, p: &Principal, id: &str, name: &str) -> Result<(Collection, Object)> {
        let db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        let c = collection(&db, p, id, false)?;
        let o = object(&db, id, name)?.ok_or_else(|| reject(404, "not-found"))?;
        Ok((c, o))
    }
    pub fn dav_put(
        &self,
        p: &Principal,
        id: &str,
        name: &str,
        uid: &str,
        raw: &[u8],
        condition: &Condition,
    ) -> Result<(bool, Object)> {
        self.dav_collection(p, id, true)?;
        let hash = self.put_blob(raw)?;
        let mut db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        collection(&tx, p, id, true)?;
        let old = object(&tx, id, name)?;
        condition.check(old.as_ref())?;
        require(
            old.as_ref().is_none_or(|o| o.uid == uid),
            403,
            "no-uid-conflict",
        )?;
        require(!tx.query_row("SELECT EXISTS(SELECT 1 FROM dav_objects WHERE collection=?1 AND uid=?2 AND name<>?3)",params![id,uid,name],|r|r.get::<_,bool>(0))?,403,"no-uid-conflict")?;
        tx.execute("INSERT INTO dav_objects(collection,name,uid,blob_hash,size,updated) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(collection,name) DO UPDATE SET uid=excluded.uid,blob_hash=excluded.blob_hash,size=excluded.size,updated=excluded.updated",params![id,name,uid,hash,raw.len() as i64,chrono::Utc::now().timestamp()])?;
        change(&tx, id, name, false)?;
        let result = object(&tx, id, name)?.unwrap();
        tx.commit()?;
        Ok((old.is_none(), result))
    }
    pub fn dav_delete(
        &self,
        p: &Principal,
        id: &str,
        name: Option<&str>,
        condition: &Condition,
    ) -> Result<()> {
        let mut db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let c = collection(&tx, p, id, true)?;
        if let Some(name) = name {
            let old = object(&tx, id, name)?.ok_or_else(|| reject(404, "not-found"))?;
            condition.check(Some(&old))?;
            tx.execute(
                "DELETE FROM dav_objects WHERE collection=?1 AND name=?2",
                params![id, name],
            )?;
            change(&tx, id, name, true)?;
        } else {
            require(c.owner == p.id, 403, "need-privileges")?;
            tx.execute("DELETE FROM dav_collections WHERE id=?1", [id])?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn dav_properties(
        &self,
        p: &Principal,
        id: &str,
        changes: Map<String, Value>,
    ) -> Result<()> {
        let mut db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut c = collection(&tx, p, id, false)?;
        let raw: String =
            tx.query_row("SELECT props FROM dav_collections WHERE id=?1", [id], |r| {
                r.get(0)
            })?;
        let mut resource: Map<String, Value> = serde_json::from_str(&raw)?;
        let raw: String = tx.query_row(
            "SELECT props FROM dav_grants WHERE collection=?1 AND principal=?2",
            params![id, p.id],
            |r| r.get(0),
        )?;
        let mut personal: Map<String, Value> = serde_json::from_str(&raw)?;
        let mut global = false;
        for (key, value) in changes {
            let local = key.starts_with("{http://apple.com/ns/ical/}")
                && matches!(
                    key.rsplit('}').next(),
                    Some("calendar-color" | "calendar-order")
                )
                || key.starts_with("{http://calendarserver.org/ns/}")
                    && key
                        .rsplit('}')
                        .next()
                        .is_some_and(|n| n == "calendar-order" || n.starts_with("default-alarm-"));
            if local {
                if value.is_null() {
                    personal.remove(&key);
                } else {
                    personal.insert(key, value);
                }
            } else {
                require(c.owner == p.id, 403, "need-privileges")?;
                global = true;
                if key == "DAV:displayname" {
                    let name = if value.is_null() {
                        c.id.as_str()
                    } else {
                        value
                            .as_str()
                            .ok_or_else(|| reject(400, "invalid-property"))?
                    };
                    require(name.len() <= 512, 400, "invalid-property")?;
                    c.name = name.into();
                } else if value.is_null() {
                    resource.remove(&key);
                    resource.remove(&legacy_key(&key));
                } else {
                    resource.insert(key, value);
                }
            }
        }
        require(
            serde_json::to_vec(&resource)?.len() <= 1024 * 1024
                && serde_json::to_vec(&personal)?.len() <= 1024 * 1024,
            507,
            "number-of-matches-within-limits",
        )?;
        tx.execute(
            "UPDATE dav_grants SET props=?1 WHERE collection=?2 AND principal=?3",
            params![serde_json::to_string(&personal)?, id, p.id],
        )?;
        if global {
            tx.execute(
                "UPDATE dav_collections SET name=?1,props=?2,version=version+1 WHERE id=?3",
                params![c.name, serde_json::to_string(&resource)?, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn dav_owner_login(&self, p: &Principal, id: &str) -> Result<Option<String>> {
        let db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        Ok(db.query_row("SELECT owner.login FROM principals owner WHERE owner.id=?1 AND EXISTS(SELECT 1 FROM dav_collections c JOIN dav_grants g ON g.collection=c.id JOIN principals member ON member.id=g.principal WHERE c.owner=owner.id AND member.id=?2 AND member.active=1)",params![id,p.id],|r|r.get(0)).optional()?)
    }
    pub fn dav_transfer(
        &self,
        p: &Principal,
        source: (&str, &str),
        destination: (&str, &str),
        moving: bool,
        overwrite: bool,
        condition: &Condition,
    ) -> Result<bool> {
        let (source, name) = source;
        let (destination, new_name) = destination;
        let mut db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let src = collection(&tx, p, source, moving)?;
        let dst = collection(&tx, p, destination, true)?;
        require(src.kind == dst.kind, 403, "supported-resourcetype")?;
        require(
            source != destination || name != new_name,
            403,
            "invalid-destination",
        )?;
        let original = object(&tx, source, name)?.ok_or_else(|| reject(404, "not-found"))?;
        condition.check(Some(&original))?;
        let old = object(&tx, destination, new_name)?;
        require(overwrite || old.is_none(), 412, "precondition-failed")?;
        if old.is_some() {
            tx.execute(
                "DELETE FROM dav_objects WHERE collection=?1 AND name=?2",
                params![destination, new_name],
            )?;
        }
        if moving {
            tx.execute(
                "DELETE FROM dav_objects WHERE collection=?1 AND name=?2",
                params![source, name],
            )?;
            change(&tx, source, name, true)?;
        }
        require(
            !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM dav_objects WHERE collection=?1 AND uid=?2)",
                params![destination, original.uid],
                |r| r.get::<_, bool>(0),
            )?,
            403,
            "no-uid-conflict",
        )?;
        tx.execute("INSERT INTO dav_objects(collection,name,uid,blob_hash,size,updated) VALUES(?1,?2,?3,?4,?5,?6)",params![destination,new_name,original.uid,original.hash,original.size as i64,original.updated])?;
        change(&tx, destination, new_name, false)?;
        tx.commit()?;
        Ok(old.is_none())
    }
    pub fn dav_sync(&self, p: &Principal, id: &str, since: Option<i64>) -> Result<SyncResult> {
        let db = self.db.lock().map_err(|_| reject(503, "unavailable"))?;
        let c = collection(&db, p, id, false)?;
        let names: Vec<(String, bool)> = if let Some(since) = since {
            require(since >= 0 && since <= c.version, 403, "valid-sync-token")?;
            db.prepare("SELECT x.name,x.deleted FROM dav_changes x WHERE x.collection=?1 AND x.version>?2 AND NOT EXISTS(SELECT 1 FROM dav_changes y WHERE y.collection=x.collection AND y.name=x.name AND y.version>x.version) ORDER BY x.version")?.query_map(params![id,since],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?
        } else {
            db.prepare("SELECT name,0 FROM dav_objects WHERE collection=?1 ORDER BY name")?
                .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        let mut result = Vec::new();
        for (name, deleted) in names {
            let o = if deleted {
                None
            } else {
                object(&db, id, &name)?
            };
            result.push((name, o));
        }
        Ok((c, result))
    }
}

#[cfg(test)]
mod compatibility_tests {
    use super::*;
    #[test]
    fn legacy_grants_migrate_without_changing_resources_or_rights() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (owner, id) = {
            let store = Store::open(dir.path())?;
            store.create_account("legacy@dav.test", "synthetic-password-long")?;
            let owner = store
                .authenticate("legacy@dav.test", b"synthetic-password-long")?
                .unwrap();
            let c = store.dav_defaults(&owner)?.remove(0);
            (owner, c.id)
        };
        {
            let db = Connection::open(dir.path().join("metadata.sqlite"))?;
            db.execute("ALTER TABLE dav_grants DROP COLUMN props", [])?;
        }
        let store = Store::open(dir.path())?;
        let c = store.dav_collection(&owner, &id, true)?;
        assert_eq!(c.owner, owner.id);
        assert_eq!(c.id, id);
        store.dav_properties(
            &owner,
            &id,
            [(
                "{http://apple.com/ns/ical/}calendar-color".into(),
                Value::String("#ABCDEF00".into()),
            )]
            .into_iter()
            .collect(),
        )?;
        drop(store);
        let store = Store::open(dir.path())?;
        assert_eq!(
            store
                .dav_collection(&owner, &id, false)?
                .props
                .get("{http://apple.com/ns/ical/}calendar-color")
                .and_then(Value::as_str),
            Some("#ABCDEF00")
        );
        Ok(())
    }
}
