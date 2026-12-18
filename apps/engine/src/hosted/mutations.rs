use super::{
    error::{ApiError, ApiResult},
    mail::{current, decode_state, keywords, state},
    store::{Actor, Kernel},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Row, Transaction};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetArgs {
    account_id: Uuid,
    if_in_state: Option<String>,
    #[serde(default)]
    create: BTreeMap<String, Value>,
    #[serde(default)]
    update: BTreeMap<String, Value>,
    #[serde(default)]
    destroy: Vec<String>,
}
fn object_error(error: &ApiError) -> Value {
    json!({"type":match error.code {"notFound"=>"notFound","forbidden"=>"forbidden","alreadyExists"=>"alreadyExists","mailboxHasEmail"=>"mailboxHasEmail","mailboxHasChild"=>"mailboxHasChild",_=>"invalidProperties"}})
}
fn patch_component(value: &str) -> ApiResult<String> {
    let mut output = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '~' {
            output.push(match chars.next() {
                Some('0') => '~',
                Some('1') => '/',
                _ => return Err(ApiError::invalid()),
            });
        } else {
            output.push(c);
        }
    }
    Ok(output)
}
impl Kernel {
    pub(super) async fn record_mail_audit(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        actor: &Actor,
        action: &str,
        resource: Uuid,
    ) -> ApiResult<()> {
        sqlx::query("INSERT INTO engine_audit(id,application,tenant_id,actor_subject,actor_principal_id,action,resource_id) VALUES($1,$2,$3,$4,$5,$6,$7)").bind(Uuid::new_v4()).bind(&self.application).bind(actor.tenant).bind(&actor.subject).bind(actor.principal).bind(action).bind(resource).execute(&mut **tx).await?;
        Ok(())
    }
    pub async fn email_set(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        if args
            .get("create")
            .and_then(Value::as_object)
            .is_some_and(|m| !m.is_empty())
        {
            return self.draft_set(actor, args).await;
        }
        let args: SetArgs = serde_json::from_value(args).map_err(|_| ApiError::invalid())?;
        if args.create.len() + args.update.len() + args.destroy.len() > 100
            || args.destroy.iter().any(|id| args.update.contains_key(id))
        {
            return Err(ApiError::invalid());
        }
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account_id, true)
            .await?;
        let old = current(&mut tx, args.account_id, "Email").await?;
        if args
            .if_in_state
            .as_ref()
            .is_some_and(|s| decode_state(s, args.account_id, "Email").ok() != Some(old))
        {
            return Err(ApiError {
                status: 409,
                code: "stateMismatch",
            });
        }
        let mut updated = Map::new();
        let mut not_updated = Map::new();
        let mut destroyed = Vec::new();
        let mut not_destroyed = Map::new();
        for (key, patch) in args.update {
            let result = match Uuid::parse_str(&key) {
                Ok(id) => {
                    self.patch_email(&mut tx, actor, args.account_id, id, patch)
                        .await
                }
                Err(_) => Err(ApiError::not_found()),
            };
            match result {
                Ok(()) => {
                    updated.insert(key, Value::Null);
                }
                Err(e) if e.status < 500 => {
                    not_updated.insert(key, object_error(&e));
                }
                Err(e) => return Err(e),
            }
        }
        for key in args.destroy {
            let result = match Uuid::parse_str(&key) {
                Ok(id) => {
                    self.destroy_email(&mut tx, actor, args.account_id, id)
                        .await
                }
                Err(_) => Err(ApiError::not_found()),
            };
            match result {
                Ok(()) => destroyed.push(key),
                Err(e) if e.status < 500 => {
                    not_destroyed.insert(key, object_error(&e));
                }
                Err(e) => return Err(e),
            }
        }
        let after = current(&mut tx, args.account_id, "Email").await?;
        tx.commit().await?;
        let not_created: Map<_, _> = args
            .create
            .into_keys()
            .map(|id| (id, json!({"type":"invalidProperties"})))
            .collect();
        Ok(
            json!({"accountId":args.account_id,"oldState":state(args.account_id,"Email",old),"newState":state(args.account_id,"Email",after),"created":{},"notCreated":not_created,"updated":updated,"notUpdated":not_updated,"destroyed":destroyed,"notDestroyed":not_destroyed}),
        )
    }
    pub(super) async fn patch_email(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        actor: &Actor,
        account: Uuid,
        id: Uuid,
        patch: Value,
    ) -> ApiResult<()> {
        let patch = patch.as_object().ok_or_else(ApiError::invalid)?;
        let row = sqlx::query(
            "SELECT keywords FROM engine_emails WHERE id=$1 AND account_id=$2 FOR UPDATE",
        )
        .bind(id)
        .bind(account)
        .fetch_one(&mut **tx)
        .await?;
        let original: Value = row.get("keywords");
        let mut wanted_keywords: BTreeMap<String, bool> =
            serde_json::from_value(original.clone()).map_err(|_| ApiError::unavailable())?;
        let old_folders: Vec<Uuid> = sqlx::query_scalar(
            "SELECT folder_id FROM engine_memberships WHERE email_id=$1 ORDER BY folder_id",
        )
        .bind(id)
        .fetch_all(&mut **tx)
        .await?;
        let mut wanted_folders: BTreeSet<_> = old_folders.iter().copied().collect();
        for (field, value) in patch {
            if field == "keywords" {
                if patch.keys().any(|k| k.starts_with("keywords/")) {
                    return Err(ApiError::invalid());
                }
                wanted_keywords =
                    serde_json::from_value(value.clone()).map_err(|_| ApiError::invalid())?;
            } else if field == "mailboxIds" {
                if patch.keys().any(|k| k.starts_with("mailboxIds/")) {
                    return Err(ApiError::invalid());
                }
                let folders: BTreeMap<Uuid, bool> =
                    serde_json::from_value(value.clone()).map_err(|_| ApiError::invalid())?;
                if folders.values().any(|v| !*v) {
                    return Err(ApiError::invalid());
                }
                wanted_folders = folders.into_keys().collect();
            } else if let Some(key) = field.strip_prefix("keywords/") {
                let key = patch_component(key)?;
                if value.is_null() {
                    wanted_keywords.remove(&key);
                } else if value == true {
                    wanted_keywords.insert(key, true);
                } else {
                    return Err(ApiError::invalid());
                }
            } else if let Some(key) = field.strip_prefix("mailboxIds/") {
                let folder =
                    Uuid::parse_str(&patch_component(key)?).map_err(|_| ApiError::invalid())?;
                if value.is_null() {
                    wanted_folders.remove(&folder);
                } else if value == true {
                    wanted_folders.insert(folder);
                } else {
                    return Err(ApiError::invalid());
                }
            } else {
                return Err(ApiError::invalid());
            }
        }
        keywords(&wanted_keywords)?;
        if wanted_folders.is_empty() || wanted_folders.len() > 100 {
            return Err(ApiError::invalid());
        }
        let destinations = wanted_folders.iter().copied().collect::<Vec<_>>();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM engine_folders WHERE id=ANY($1) AND account_id=$2",
        )
        .bind(&destinations)
        .bind(account)
        .fetch_one(&mut **tx)
        .await?;
        if count != destinations.len() as i64 {
            return Err(ApiError::not_found());
        }
        let next_keywords = json!(wanted_keywords);
        let old: BTreeSet<_> = old_folders.iter().copied().collect();
        if next_keywords == original && old == wanted_folders {
            return Ok(());
        }
        for folder in old.difference(&wanted_folders) {
            sqlx::query("DELETE FROM engine_memberships WHERE email_id=$1 AND folder_id=$2")
                .bind(id)
                .bind(folder)
                .execute(&mut **tx)
                .await?;
        }
        for folder in wanted_folders.difference(&old) {
            let uid = Self::allocate_uid(tx, account, *folder).await?;
            sqlx::query("INSERT INTO engine_memberships(id,account_id,folder_id,email_id,uid) VALUES($1,$2,$3,$4,$5)").bind(Uuid::new_v4()).bind(account).bind(folder).bind(id).bind(uid).execute(&mut **tx).await?;
        }
        sqlx::query("UPDATE engine_emails SET keywords=$1 WHERE id=$2 AND account_id=$3")
            .bind(next_keywords)
            .bind(id)
            .bind(account)
            .execute(&mut **tx)
            .await?;
        let mut changes = vec![("Email", id, "updated")];
        for folder in old.union(&wanted_folders) {
            changes.push(("Mailbox", *folder, "updated"));
        }
        Self::changes(tx, account, &changes).await?;
        self.record_mail_audit(tx, actor, "email.update", id)
            .await?;
        Ok(())
    }
    pub(super) async fn destroy_email(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        actor: &Actor,
        account: Uuid,
        id: Uuid,
    ) -> ApiResult<()> {
        let thread: Uuid = sqlx::query_scalar(
            "SELECT thread_id FROM engine_emails WHERE id=$1 AND account_id=$2 FOR UPDATE",
        )
        .bind(id)
        .bind(account)
        .fetch_one(&mut **tx)
        .await?;
        let folders: Vec<Uuid> = sqlx::query_scalar(
            "DELETE FROM engine_memberships WHERE email_id=$1 RETURNING folder_id",
        )
        .bind(id)
        .fetch_all(&mut **tx)
        .await?;
        sqlx::query("DELETE FROM engine_emails WHERE id=$1 AND account_id=$2")
            .bind(id)
            .bind(account)
            .execute(&mut **tx)
            .await?;
        let still_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM engine_emails WHERE account_id=$1 AND thread_id=$2)",
        )
        .bind(account)
        .bind(thread)
        .fetch_one(&mut **tx)
        .await?;
        let mut changes = vec![
            ("Email", id, "destroyed"),
            (
                "Thread",
                thread,
                if still_exists { "updated" } else { "destroyed" },
            ),
        ];
        for folder in folders {
            changes.push(("Mailbox", folder, "updated"));
        }
        Self::changes(tx, account, &changes).await?;
        self.record_mail_audit(tx, actor, "email.destroy", id)
            .await?;
        Ok(())
    }
    pub async fn mailbox_set(
        &self,
        actor: &Actor,
        args: Value,
        creation_ids: &Map<String, Value>,
    ) -> ApiResult<Value> {
        let args: SetArgs = serde_json::from_value(args).map_err(|_| ApiError::invalid())?;
        if args.create.len() + args.update.len() + args.destroy.len() > 100 {
            return Err(ApiError::invalid());
        }
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account_id, true)
            .await?;
        let old = current(&mut tx, args.account_id, "Mailbox").await?;
        if args
            .if_in_state
            .as_ref()
            .is_some_and(|s| decode_state(s, args.account_id, "Mailbox").ok() != Some(old))
        {
            return Err(ApiError {
                status: 409,
                code: "stateMismatch",
            });
        }
        let mut created = Map::new();
        let mut not_created = Map::new();
        let mut updated = Map::new();
        let mut not_updated = Map::new();
        let mut destroyed = Vec::new();
        let mut not_destroyed = Map::new();
        let mut ids = creation_ids.clone();
        let mut pending = args.create;
        while !pending.is_empty() {
            let ready = pending
                .iter()
                .find(|(_, value)| {
                    value["parentId"]
                        .as_str()
                        .and_then(|s| s.strip_prefix('#'))
                        .is_none_or(|key| !pending.contains_key(key))
                })
                .map(|(key, _)| key.clone());
            let Some(key) = ready else {
                for key in pending.keys() {
                    not_created.insert(
                        key.clone(),
                        json!({"type":"invalidProperties","properties":["parentId"]}),
                    );
                }
                break;
            };
            let mut value = pending.remove(&key).expect("selected pending create");
            if args.destroy.iter().any(|id| id == &format!("#{key}")) {
                not_created.insert(key, json!({"type":"willDestroy"}));
                continue;
            }
            let result = if super::creation_ids::record(&mut value, &ids).is_err() {
                Err(ApiError::invalid())
            } else {
                self.put_folder(&mut tx, actor, args.account_id, None, value)
                    .await
            };
            match result {
                Ok(id) => {
                    ids.insert(key.clone(), json!(id));
                    created.insert(key, json!({"id":id}));
                }
                Err(e) if e.status < 500 => {
                    not_created.insert(key, object_error(&e));
                }
                Err(e) => return Err(e),
            }
        }
        for (key, mut value) in args.update {
            let key = super::creation_ids::resolve(&key, &ids);
            if super::creation_ids::record(&mut value, &ids).is_err() {
                not_updated.insert(key, json!({"type":"invalidProperties"}));
                continue;
            }
            let result = match Uuid::parse_str(&key) {
                Ok(id) => {
                    self.put_folder(&mut tx, actor, args.account_id, Some(id), value)
                        .await
                }
                Err(_) => Err(ApiError::not_found()),
            };
            match result {
                Ok(_) => {
                    updated.insert(key, Value::Null);
                }
                Err(e) if e.status < 500 => {
                    not_updated.insert(key, object_error(&e));
                }
                Err(e) => return Err(e),
            }
        }
        for key in args.destroy {
            let key = super::creation_ids::resolve(&key, &ids);
            let result = match Uuid::parse_str(&key) {
                Ok(id) => {
                    self.destroy_folder(&mut tx, actor, args.account_id, id)
                        .await
                }
                Err(_) => Err(ApiError::not_found()),
            };
            match result {
                Ok(()) => destroyed.push(key),
                Err(e) if e.status < 500 => {
                    not_destroyed.insert(key, object_error(&e));
                }
                Err(e) => return Err(e),
            }
        }
        let after = current(&mut tx, args.account_id, "Mailbox").await?;
        tx.commit().await?;
        Ok(
            json!({"accountId":args.account_id,"oldState":state(args.account_id,"Mailbox",old),"newState":state(args.account_id,"Mailbox",after),"created":created,"notCreated":not_created,"updated":updated,"notUpdated":not_updated,"destroyed":destroyed,"notDestroyed":not_destroyed}),
        )
    }
    async fn put_folder(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        actor: &Actor,
        account: Uuid,
        id: Option<Uuid>,
        value: Value,
    ) -> ApiResult<Uuid> {
        let patch = value.as_object().ok_or_else(ApiError::invalid)?;
        if patch
            .keys()
            .any(|key| !matches!(key.as_str(), "name" | "parentId"))
        {
            return Err(ApiError::invalid());
        }
        let previous = if let Some(id) = id {
            Some(sqlx::query("SELECT name,parent_id,role FROM engine_folders WHERE id=$1 AND account_id=$2 FOR UPDATE").bind(id).bind(account).fetch_one(&mut **tx).await?)
        } else {
            None
        };
        if previous
            .as_ref()
            .is_some_and(|r| r.get::<Option<String>, _>("role").is_some())
        {
            return Err(ApiError::forbidden());
        }
        let name = if let Some(name) = patch.get("name") {
            name.as_str().ok_or_else(ApiError::invalid)?.to_string()
        } else {
            previous
                .as_ref()
                .map(|r| r.get("name"))
                .ok_or_else(ApiError::invalid)?
        };
        if name.is_empty()
            || name.len() > 180
            || name == "."
            || name == ".."
            || name.chars().any(|c| c.is_control() || c == '/')
        {
            return Err(ApiError::invalid());
        }
        let parent = if let Some(parent) = patch.get("parentId") {
            if parent.is_null() {
                None
            } else {
                Some(
                    Uuid::parse_str(parent.as_str().ok_or_else(ApiError::invalid)?)
                        .map_err(|_| ApiError::invalid())?,
                )
            }
        } else {
            previous.as_ref().and_then(|r| r.get("parent_id"))
        };
        if let Some(parent) = parent {
            let chain:Vec<Uuid>=sqlx::query_scalar("WITH RECURSIVE parents AS (SELECT id,parent_id,1 AS depth FROM engine_folders WHERE id=$1 AND account_id=$2 UNION ALL SELECT f.id,f.parent_id,p.depth+1 FROM engine_folders f JOIN parents p ON f.id=p.parent_id WHERE f.account_id=$2 AND p.depth<32) SELECT id FROM parents").bind(parent).bind(account).fetch_all(&mut **tx).await?;
            if chain.is_empty() {
                return Err(ApiError::not_found());
            }
            if chain.len() >= 32 || id.is_some_and(|id| chain.contains(&id)) {
                return Err(ApiError::invalid());
            }
        }
        let duplicate:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM engine_folders WHERE account_id=$1 AND parent_id IS NOT DISTINCT FROM $2 AND name=$3 AND ($4::uuid IS NULL OR id<>$4))").bind(account).bind(parent).bind(&name).bind(id).fetch_one(&mut **tx).await?;
        if duplicate {
            return Err(ApiError {
                status: 409,
                code: "alreadyExists",
            });
        }
        let folder = id.unwrap_or_else(Uuid::new_v4);
        if let Some(previous) = previous {
            if previous.get::<String, _>("name") == name
                && previous.get::<Option<Uuid>, _>("parent_id") == parent
            {
                return Ok(folder);
            }
            sqlx::query(
                "UPDATE engine_folders SET name=$1,parent_id=$2 WHERE id=$3 AND account_id=$4",
            )
            .bind(name)
            .bind(parent)
            .bind(folder)
            .bind(account)
            .execute(&mut **tx)
            .await?;
        } else {
            sqlx::query("INSERT INTO engine_folders(id,account_id,name,parent_id,uid_validity) VALUES($1,$2,$3,$4,$5)").bind(folder).bind(account).bind(name).bind(parent).bind(i64::from(rand::random::<u32>().max(1))).execute(&mut **tx).await?;
        }
        Self::changes(
            tx,
            account,
            &[(
                "Mailbox",
                folder,
                if id.is_some() { "updated" } else { "created" },
            )],
        )
        .await?;
        self.record_mail_audit(
            tx,
            actor,
            if id.is_some() {
                "folder.update"
            } else {
                "folder.create"
            },
            folder,
        )
        .await?;
        Ok(folder)
    }
    async fn destroy_folder(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        actor: &Actor,
        account: Uuid,
        id: Uuid,
    ) -> ApiResult<()> {
        let role: Option<String> = sqlx::query_scalar(
            "SELECT role FROM engine_folders WHERE id=$1 AND account_id=$2 FOR UPDATE",
        )
        .bind(id)
        .bind(account)
        .fetch_one(&mut **tx)
        .await?;
        if role.is_some() {
            return Err(ApiError::forbidden());
        }
        let children: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM engine_folders WHERE parent_id=$1)")
                .bind(id)
                .fetch_one(&mut **tx)
                .await?;
        if children {
            return Err(ApiError {
                status: 409,
                code: "mailboxHasChild",
            });
        }
        let messages: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM engine_memberships WHERE folder_id=$1)",
        )
        .bind(id)
        .fetch_one(&mut **tx)
        .await?;
        if messages {
            return Err(ApiError {
                status: 409,
                code: "mailboxHasEmail",
            });
        }
        sqlx::query("DELETE FROM engine_folders WHERE id=$1 AND account_id=$2")
            .bind(id)
            .bind(account)
            .execute(&mut **tx)
            .await?;
        Self::changes(tx, account, &[("Mailbox", id, "destroyed")]).await?;
        self.record_mail_audit(tx, actor, "folder.destroy", id)
            .await?;
        Ok(())
    }
}
