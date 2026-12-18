use super::{
    content::raw_blob_id,
    error::{ApiError, ApiResult},
    store::{Actor, Kernel},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Row, Transaction};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GetArgs {
    account_id: Uuid,
    ids: Option<Vec<String>>,
    properties: Option<Vec<String>>,
    fetch_text_body_values: Option<bool>,
    #[serde(rename = "fetchHTMLBodyValues")]
    fetch_html_body_values: Option<bool>,
    fetch_all_body_values: Option<bool>,
    max_body_value_bytes: Option<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct QueryArgs {
    account_id: Uuid,
    filter: Option<Value>,
    sort: Option<Vec<Comparator>>,
    position: Option<u64>,
    limit: Option<u64>,
    calculate_total: Option<bool>,
    collapse_threads: Option<bool>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Comparator {
    property: String,
    #[serde(default = "yes")]
    is_ascending: bool,
}
fn yes() -> bool {
    true
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EmailFilter {
    in_mailbox: Option<Uuid>,
    has_keyword: Option<String>,
    not_keyword: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChangesArgs {
    account_id: Uuid,
    since_state: String,
    max_changes: Option<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImportArgs {
    account_id: Uuid,
    emails: BTreeMap<String, ImportEmail>,
    if_in_state: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ImportEmail {
    blob_id: String,
    mailbox_ids: BTreeMap<Uuid, bool>,
    #[serde(default)]
    keywords: BTreeMap<String, bool>,
    received_at: Option<chrono::DateTime<chrono::Utc>>,
}
struct PreparedImport {
    item: ImportEmail,
    upload: Uuid,
    hash: String,
    size: i64,
    metadata: Value,
}
fn import_error(error: &ApiError) -> Value {
    json!({"type":match error.code {"invalidEmail"=>"invalidEmail","forbidden"=>"forbidden","notFound"=>"notFound",_=>"invalidProperties"}})
}
pub fn state(account: Uuid, kind: &str, value: i64) -> String {
    URL_SAFE_NO_PAD.encode(format!("v1:{account}:{kind}:{value}"))
}
pub(super) fn decode_state(value: &str, account: Uuid, kind: &str) -> ApiResult<i64> {
    let bytes = URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| cannot_changes())?;
    let text = String::from_utf8(bytes).map_err(|_| cannot_changes())?;
    let prefix = format!("v1:{account}:{kind}:");
    let result: i64 = text
        .strip_prefix(&prefix)
        .ok_or_else(cannot_changes)?
        .parse()
        .map_err(|_| cannot_changes())?;
    if result < 0 {
        return Err(cannot_changes());
    }
    Ok(result)
}
fn cannot_changes() -> ApiError {
    ApiError {
        status: 400,
        code: "cannotCalculateChanges",
    }
}
pub(super) async fn current(
    tx: &mut Transaction<'_, Postgres>,
    account: Uuid,
    kind: &str,
) -> ApiResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(max(state),0) FROM engine_changes WHERE account_id=$1 AND object_type=$2",
    )
    .bind(account)
    .bind(kind)
    .fetch_one(&mut **tx)
    .await?)
}
pub(super) fn keywords(values: &BTreeMap<String, bool>) -> ApiResult<()> {
    if values.len() > 64
        || values.iter().any(|(k, v)| {
            !v || k.is_empty()
                || k.len() > 128
                || imap_codec::imap_types::core::Atom::try_from(k.as_str()).is_err()
        })
    {
        Err(ApiError::invalid())
    } else {
        Ok(())
    }
}
fn project(
    mut value: Value,
    properties: &Option<Vec<String>>,
    allowed: &[&str],
) -> ApiResult<Value> {
    if let Some(properties) = properties {
        if properties.len() > allowed.len()
            || properties.iter().any(|p| !allowed.contains(&p.as_str()))
        {
            return Err(ApiError::invalid());
        }
        value
            .as_object_mut()
            .ok_or_else(ApiError::invalid)?
            .retain(|key, _| key == "id" || properties.contains(key));
    } else {
        value
            .as_object_mut()
            .ok_or_else(ApiError::invalid)?
            .retain(|key, _| allowed.contains(&key.as_str()));
    }
    Ok(value)
}
const MAILBOX_PROPERTIES: &[&str] = &[
    "id",
    "name",
    "parentId",
    "role",
    "sortOrder",
    "totalEmails",
    "unreadEmails",
    "totalThreads",
    "unreadThreads",
    "myRights",
    "isSubscribed",
];
const EMAIL_PROPERTIES: &[&str] = &[
    "id",
    "blobId",
    "threadId",
    "mailboxIds",
    "keywords",
    "size",
    "receivedAt",
    "subject",
    "from",
    "to",
    "cc",
    "bcc",
    "replyTo",
    "sender",
    "messageId",
    "inReplyTo",
    "references",
    "sentAt",
    "preview",
    "hasAttachment",
    "textBody",
    "htmlBody",
    "attachments",
    "bodyValues",
];
impl Kernel {
    async fn mailbox_rows(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        actor: &Actor,
        account: Uuid,
    ) -> ApiResult<Vec<Value>> {
        let modify: bool = sqlx::query_scalar(
            "SELECT can_modify FROM engine_grants WHERE account_id=$1 AND principal_id=$2",
        )
        .bind(account)
        .bind(actor.principal)
        .fetch_one(&mut **tx)
        .await?;
        let send:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM engine_send_as s JOIN engine_addresses a ON a.id=s.address_id WHERE s.account_id=$1 AND s.principal_id=$2 AND a.active)").bind(account).bind(actor.principal).fetch_one(&mut **tx).await?;
        let rows=sqlx::query("SELECT f.id,f.name,f.role,f.parent_id,count(e.id) AS total,count(e.id) FILTER(WHERE NOT e.keywords ? '$seen') AS unread,count(DISTINCT e.thread_id) AS threads,count(DISTINCT e.thread_id) FILTER(WHERE NOT e.keywords ? '$seen') AS unread_threads FROM engine_folders f LEFT JOIN engine_memberships m ON m.folder_id=f.id LEFT JOIN engine_emails e ON e.id=m.email_id WHERE f.account_id=$1 GROUP BY f.id ORDER BY f.id").bind(account).fetch_all(&mut **tx).await?;
        Ok(rows.into_iter().map(|r|{let role:Option<String>=r.get("role");json!({"id":r.get::<Uuid,_>("id"),"name":r.get::<String,_>("name"),"role":role,"parentId":r.get::<Option<Uuid>,_>("parent_id"),"sortOrder":0,"totalEmails":r.get::<i64,_>("total"),"unreadEmails":r.get::<i64,_>("unread"),"totalThreads":r.get::<i64,_>("threads"),"unreadThreads":r.get::<i64,_>("unread_threads"),"isSubscribed":true,"myRights":{"mayReadItems":true,"mayAddItems":modify,"mayRemoveItems":modify,"maySetSeen":modify,"maySetKeywords":modify,"mayCreateChild":modify,"mayRename":modify && role.is_none(),"mayDelete":modify && role.is_none(),"maySubmit":send}})}).collect())
    }
    pub async fn mail_get(&self, actor: &Actor, kind: &str, args: Value) -> ApiResult<Value> {
        let args: GetArgs = serde_json::from_value(args).map_err(|_| ApiError::invalid())?;
        if args.ids.as_ref().is_some_and(|ids| ids.len() > 100) {
            return Err(ApiError::invalid());
        }
        let allowed = if kind == "Mailbox" {
            MAILBOX_PROPERTIES
        } else {
            EMAIL_PROPERTIES
        };
        if args.properties.as_ref().is_some_and(|p| {
            p.len() > allowed.len() || p.iter().any(|name| !allowed.contains(&name.as_str()))
        }) {
            return Err(ApiError::invalid());
        }
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account_id, false)
            .await?;
        let at = current(&mut tx, args.account_id, kind).await?;
        let mut objects = if kind == "Mailbox" {
            self.mailbox_rows(&mut tx, actor, args.account_id).await?
        } else {
            if args.ids.is_none() {
                return Err(ApiError::invalid());
            }
            let ids: Vec<Uuid> = args
                .ids
                .as_ref()
                .unwrap()
                .iter()
                .filter_map(|s| Uuid::parse_str(s).ok())
                .collect();
            let rows=sqlx::query("SELECT e.*,COALESCE((SELECT jsonb_object_agg(m.folder_id::text,true) FROM engine_memberships m WHERE m.email_id=e.id),'{}'::jsonb) AS mailboxes FROM engine_emails e WHERE e.account_id=$1 AND e.id=ANY($2) ORDER BY e.id").bind(args.account_id).bind(&ids).fetch_all(&mut *tx).await?;
            rows.into_iter()
                .map(|r| {
                    let id: Uuid = r.get("id");
                    let received: chrono::DateTime<chrono::Utc> = r.get("received_at");
                    let mut parsed: Value = r.get("parsed");
                    let object = parsed
                        .as_object_mut()
                        .expect("database parsed object constraint");
                    for field in ["subject", "messageId", "inReplyTo", "references", "sentAt"] {
                        object.entry(field.to_owned()).or_insert(Value::Null);
                    }
                    object.insert("id".into(), json!(id));
                    object.insert("blobId".into(), json!(raw_blob_id(id)));
                    object.insert("threadId".into(), json!(r.get::<Uuid, _>("thread_id")));
                    object.insert("mailboxIds".into(), r.get("mailboxes"));
                    object.insert("keywords".into(), r.get("keywords"));
                    object.insert("size".into(), json!(r.get::<i64, _>("size")));
                    object.insert(
                        "receivedAt".into(),
                        json!(received.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)),
                    );
                    let mut selected = BTreeSet::new();
                    if args.fetch_all_body_values == Some(true)
                        && let Some(values) = object.get("bodyValues").and_then(Value::as_object)
                    {
                        selected.extend(values.keys().cloned());
                    }
                    for (flag, field) in [
                        (args.fetch_text_body_values, "textBody"),
                        (args.fetch_html_body_values, "htmlBody"),
                    ] {
                        if flag == Some(true)
                            && let Some(parts) = object.get(field).and_then(Value::as_array)
                        {
                            selected.extend(
                                parts
                                    .iter()
                                    .filter_map(|v| v["partId"].as_str().map(str::to_string)),
                            );
                        }
                    }
                    if let Some(values) =
                        object.get_mut("bodyValues").and_then(Value::as_object_mut)
                    {
                        values.retain(|id, _| selected.contains(id));
                        for value in values.values_mut() {
                            if let Some(text) = value["value"].as_str() {
                                let max = args.max_body_value_bytes.unwrap_or(65536).min(65536);
                                let mut cutoff = text.len().min(max);
                                while !text.is_char_boundary(cutoff) {
                                    cutoff -= 1;
                                }
                                let truncated = cutoff < text.len() || value["isTruncated"] == true;
                                let text = text[..cutoff].to_string();
                                value["value"] = json!(text);
                                value["isTruncated"] = json!(truncated);
                            }
                        }
                    }
                    parsed
                })
                .collect()
        };
        let mut list = Vec::new();
        let mut not_found = Vec::new();
        let allowed = if kind == "Mailbox" {
            MAILBOX_PROPERTIES
        } else {
            EMAIL_PROPERTIES
        };
        if let Some(ids) = &args.ids {
            for id in ids {
                if let Some(index) = objects
                    .iter()
                    .position(|o| o["id"].as_str() == Some(id.as_str()))
                {
                    list.push(project(objects[index].clone(), &args.properties, allowed)?);
                } else {
                    not_found.push(id.clone());
                }
            }
        } else {
            if objects.len() > 100 {
                return Err(ApiError::invalid());
            }
            for value in objects.drain(..) {
                list.push(project(value, &args.properties, allowed)?);
            }
        }
        tx.commit().await?;
        Ok(
            json!({"accountId":args.account_id,"state":state(args.account_id,kind,at),"list":list,"notFound":not_found}),
        )
    }
    pub async fn mail_query(&self, actor: &Actor, kind: &str, args: Value) -> ApiResult<Value> {
        let args: QueryArgs = serde_json::from_value(args).map_err(|_| ApiError::invalid())?;
        let position = args.position.unwrap_or(0);
        let limit = args.limit.unwrap_or(50);
        if position > 10000
            || limit > 1000
            || kind != "Email" && args.collapse_threads == Some(true)
        {
            return Err(ApiError::invalid());
        }
        let sorts = args.sort.unwrap_or_default();
        if sorts.len() > 1
            || sorts.first().is_some_and(|s| {
                if kind == "Email" {
                    s.property != "receivedAt"
                } else {
                    s.property != "name"
                }
            })
        {
            return Err(ApiError::invalid());
        }
        let ascending = sorts.first().map_or(kind == "Mailbox", |s| s.is_ascending);
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account_id, false)
            .await?;
        let at = current(&mut tx, args.account_id, kind).await?;
        let mut q = sqlx::QueryBuilder::<Postgres>::new(if kind == "Email" {
            "SELECT e.id,e.thread_id,e.received_at AS ordered FROM engine_emails e WHERE e.account_id="
        } else {
            "SELECT e.id,e.name AS ordered FROM engine_folders e WHERE e.account_id="
        });
        q.push_bind(args.account_id);
        if kind == "Email" {
            let filter: EmailFilter = serde_json::from_value(args.filter.unwrap_or(json!({})))
                .map_err(|_| ApiError::invalid())?;
            if let Some(folder) = filter.in_mailbox {
                q.push(" AND EXISTS(SELECT 1 FROM engine_memberships m WHERE m.email_id=e.id AND m.folder_id=").push_bind(folder).push(")");
            }
            if let Some(keyword) = filter.has_keyword {
                q.push(" AND e.keywords ? ").push_bind(keyword);
            }
            if let Some(keyword) = filter.not_keyword {
                q.push(" AND NOT(e.keywords ? ")
                    .push_bind(keyword)
                    .push(")");
            }
        } else if args.filter.is_some_and(|v| v != json!({})) {
            return Err(ApiError::invalid());
        }
        q.push(if ascending {
            " ORDER BY ordered ASC,e.id ASC LIMIT 10001"
        } else {
            " ORDER BY ordered DESC,e.id DESC LIMIT 10001"
        });
        let rows = q.build().fetch_all(&mut *tx).await?;
        if rows.len() > 10000 {
            return Err(ApiError::invalid());
        }
        let mut seen_threads = BTreeSet::new();
        let rows = rows
            .into_iter()
            .filter(|r| {
                args.collapse_threads != Some(true)
                    || seen_threads.insert(r.get::<Uuid, _>("thread_id"))
            })
            .collect::<Vec<_>>();
        let total = rows.len();
        let ids: Vec<Uuid> = rows
            .into_iter()
            .skip(position as usize)
            .take(limit as usize)
            .map(|r| r.get("id"))
            .collect();
        let mut result = json!({"accountId":args.account_id,"queryState":state(args.account_id,kind,at),"canCalculateChanges":false,"position":position,"ids":ids,"limit":limit});
        if args.calculate_total == Some(true) {
            result["total"] = json!(total);
        }
        tx.commit().await?;
        Ok(result)
    }
    pub async fn mail_changes(&self, actor: &Actor, kind: &str, args: Value) -> ApiResult<Value> {
        let args: ChangesArgs = serde_json::from_value(args).map_err(|_| ApiError::invalid())?;
        let since = decode_state(&args.since_state, args.account_id, kind)?;
        let max = args.max_changes.unwrap_or(1000);
        if !(1..=1000).contains(&max) {
            return Err(ApiError::invalid());
        }
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account_id, false)
            .await?;
        let at = current(&mut tx, args.account_id, kind).await?;
        if since > at {
            return Err(cannot_changes());
        }
        let rows=sqlx::query("SELECT state,object_id,change_kind FROM engine_changes WHERE account_id=$1 AND object_type=$2 AND state>$3 AND state<=$4 ORDER BY state,object_id LIMIT 10001").bind(args.account_id).bind(kind).bind(since).bind(at).fetch_all(&mut *tx).await?;
        if rows.len() > 10000 {
            return Err(cannot_changes());
        }
        let mut grouped = BTreeMap::<i64, Vec<(Uuid, String)>>::new();
        for row in rows {
            grouped
                .entry(row.get("state"))
                .or_default()
                .push((row.get("object_id"), row.get("change_kind")));
        }
        let mut objects = BTreeMap::<Uuid, (String, String)>::new();
        let mut boundary = since;
        for (checkpoint, items) in grouped {
            let mut ids = objects.keys().copied().collect::<BTreeSet<_>>();
            ids.extend(items.iter().map(|(id, _)| *id));
            if ids.len() > max {
                if boundary == since {
                    return Err(cannot_changes());
                }
                break;
            }
            for (id, change) in items {
                objects
                    .entry(id)
                    .and_modify(|(_, last)| *last = change.clone())
                    .or_insert((change.clone(), change));
            }
            boundary = checkpoint;
        }
        if objects.is_empty() {
            boundary = at;
        }
        let mut created = Vec::new();
        let mut updated = Vec::new();
        let mut destroyed = Vec::new();
        for (id, (first, last)) in objects {
            if first == "created" {
                if last != "destroyed" {
                    created.push(id);
                }
            } else if last == "destroyed" {
                destroyed.push(id);
            } else {
                updated.push(id);
            }
        }
        tx.commit().await?;
        let mut result = json!({"accountId":args.account_id,"oldState":args.since_state,"newState":state(args.account_id,kind,boundary),"hasMoreChanges":boundary<at,"created":created,"updated":updated,"destroyed":destroyed});
        if kind == "Mailbox" {
            result["updatedProperties"] = Value::Null;
        }
        Ok(result)
    }
    pub async fn mail_import(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        let args: ImportArgs = serde_json::from_value(args).map_err(|_| ApiError::invalid())?;
        if args.emails.len() > 100 {
            return Err(ApiError::invalid());
        }
        let mut initial = self.pool.begin().await?;
        self.lock_account(&mut initial, actor, args.account_id, true)
            .await?;
        initial.commit().await?;
        let mut prepared = Vec::new();
        let mut not_created = Map::new();
        for (creation, item) in args.emails {
            match self.prepare_import(actor, args.account_id, item).await {
                Ok(item) => prepared.push((creation, item)),
                Err(error) if error.status < 500 => {
                    not_created.insert(creation, import_error(&error));
                }
                Err(error) => return Err(error),
            }
        }
        // Blob work is outside the write transaction. Recheck state/access once at
        // the actual serialized mutation boundary, then commit the complete batch.
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account_id, true)
            .await?;
        let before = current(&mut tx, args.account_id, "Email").await?;
        if args
            .if_in_state
            .as_ref()
            .is_some_and(|s| decode_state(s, args.account_id, "Email").ok() != Some(before))
        {
            return Err(ApiError {
                status: 409,
                code: "stateMismatch",
            });
        }
        let mut created = Map::new();
        for (creation, item) in prepared {
            match self
                .import_prepared(&mut tx, actor, args.account_id, item)
                .await
            {
                Ok(value) => {
                    created.insert(creation, value);
                }
                Err(error) if error.status < 500 => {
                    not_created.insert(creation, import_error(&error));
                }
                Err(error) => return Err(error),
            }
        }
        let after = current(&mut tx, args.account_id, "Email").await?;
        tx.commit().await?;
        Ok(
            json!({"accountId":args.account_id,"oldState":state(args.account_id,"Email",before),"newState":state(args.account_id,"Email",after),"created":created,"notCreated":not_created}),
        )
    }
    async fn prepare_import(
        &self,
        actor: &Actor,
        account: Uuid,
        item: ImportEmail,
    ) -> ApiResult<PreparedImport> {
        keywords(&item.keywords)?;
        if item.mailbox_ids.is_empty()
            || item.mailbox_ids.len() > 100
            || item.mailbox_ids.values().any(|v| !*v)
        {
            return Err(ApiError::invalid());
        }
        let upload = Uuid::parse_str(
            item.blob_id
                .strip_prefix("u_")
                .ok_or_else(ApiError::not_found)?,
        )
        .map_err(|_| ApiError::not_found())?;
        let (hash, size, metadata) = self.upload_metadata(actor, account, upload).await?;
        Ok(PreparedImport {
            item,
            upload,
            hash,
            size,
            metadata,
        })
    }
    async fn import_prepared(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        actor: &Actor,
        account: Uuid,
        prepared: PreparedImport,
    ) -> ApiResult<Value> {
        let PreparedImport {
            item,
            upload,
            hash,
            size,
            metadata,
        } = prepared;
        sqlx::query("SELECT id FROM engine_uploads WHERE id=$1 AND account_id=$2 AND principal_id=$3 AND expires_at>now() FOR SHARE").bind(upload).bind(account).bind(actor.principal).fetch_one(&mut **tx).await?;
        let folders = item.mailbox_ids.keys().copied().collect::<Vec<_>>();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM engine_folders WHERE id=ANY($1) AND account_id=$2",
        )
        .bind(&folders)
        .bind(account)
        .fetch_one(&mut **tx)
        .await?;
        if count != folders.len() as i64 {
            return Err(ApiError::not_found());
        }
        let id = Uuid::new_v4();
        let thread = self.assign_thread(tx, account, &metadata, None).await?;
        let thread_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM engine_emails WHERE account_id=$1 AND thread_id=$2)",
        )
        .bind(account)
        .bind(thread)
        .fetch_one(&mut **tx)
        .await?;
        let received = item.received_at.unwrap_or_else(chrono::Utc::now);
        sqlx::query("INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,keywords,parsed) VALUES($1,$2,$3,$4,$5,$6,$7,$8)").bind(id).bind(account).bind(hash).bind(size).bind(received).bind(thread).bind(json!(item.keywords)).bind(metadata).execute(&mut **tx).await?;
        let mut changes = vec![
            ("Email", id, "created"),
            (
                "Thread",
                thread,
                if thread_exists { "updated" } else { "created" },
            ),
        ];
        for folder in folders {
            let uid = Self::allocate_uid(tx, account, folder).await?;
            sqlx::query("INSERT INTO engine_memberships(id,account_id,folder_id,email_id,uid) VALUES($1,$2,$3,$4,$5)").bind(Uuid::new_v4()).bind(account).bind(folder).bind(id).bind(uid).execute(&mut **tx).await?;
            changes.push(("Mailbox", folder, "updated"));
        }
        Self::changes(tx, account, &changes).await?;
        self.record_mail_audit(tx, actor, "email.import", id)
            .await?;
        Ok(json!({"id":id,"blobId":raw_blob_id(id),"threadId":thread,"size":size}))
    }
}
