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
pub(super) struct GetArgs {
    pub account_id: Uuid,
    pub ids: Option<Vec<String>>,
    pub properties: Option<Vec<String>>,
    pub body_properties: Option<Vec<String>>,
    pub fetch_text_body_values: Option<bool>,
    #[serde(rename = "fetchHTMLBodyValues")]
    pub fetch_html_body_values: Option<bool>,
    pub fetch_all_body_values: Option<bool>,
    pub max_body_value_bytes: Option<usize>,
}
impl GetArgs {
    pub fn needs_mime(&self) -> bool {
        self.properties.as_ref().is_none_or(|p| {
            p.iter().any(|s| {
                [
                    "bodyStructure",
                    "textBody",
                    "htmlBody",
                    "attachments",
                    "bodyValues",
                ]
                .contains(&s.as_str())
            })
        })
    }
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
    metadata: super::header_cache::Write,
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
        value
            .as_object_mut()
            .ok_or_else(ApiError::invalid)?
            .retain(|key, _| key == "id" || properties.contains(key));
    } else {
        value
            .as_object_mut()
            .ok_or_else(ApiError::invalid)?
            .retain(|key, _| key != "kurrierReplyContext" && allowed.contains(&key.as_str()));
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
pub(super) const EMAIL_PROPERTIES: &[&str] = &[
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
    "bodyStructure",
    "headers",
    "kurrierReplyContext",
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
        if kind == "Email" {
            if let Some(properties) = &args.properties {
                super::header_projection::validate(properties, EMAIL_PROPERTIES)?;
            }
        } else if args.properties.as_ref().is_some_and(|p| {
            p.len() > allowed.len() || p.iter().any(|name| !allowed.contains(&name.as_str()))
        }) {
            return Err(ApiError::invalid());
        }
        super::mime_parts::validate_fields(args.body_properties.as_deref())?;
        let root_headers = super::header_projection::requested(args.properties.as_deref());
        let body_headers = super::header_projection::requested(args.body_properties.as_deref());
        if kind != "Email"
            && (root_headers
                || body_headers
                || args
                    .body_properties
                    .as_ref()
                    .is_some_and(|f| f.len() > super::mime_parts::FIELDS.len()))
        {
            return Err(ApiError::invalid());
        }
        let needs_mime = kind == "Email" && args.needs_mime();
        if kind == "Email" && (root_headers || needs_mime && body_headers) {
            return self.mail_get_headers(actor, args).await;
        }
        let mut references = BTreeMap::new();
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
            if needs_mime
                && rows
                    .iter()
                    .try_fold(0i64, |sum, r| sum.checked_add(r.get::<i64, _>("size")))
                    .is_none_or(|sum| sum > crate::blob::MAX_BLOB as i64)
            {
                return Err(ApiError {
                    status: 413,
                    code: "tooLarge",
                });
            }
            tx.commit().await?;
            let mut converted = Vec::new();
            for r in rows {
                let id: Uuid = r.get("id");
                let received: chrono::DateTime<chrono::Utc> = r.get("received_at");
                let mut parsed: Value = r.get("parsed");
                let object = parsed
                    .as_object_mut()
                    .expect("database parsed object constraint");
                for field in ["subject", "messageId", "inReplyTo", "references", "sentAt"] {
                    object.entry(field.to_owned()).or_insert(Value::Null);
                }
                let hash: String = r.get("blob_hash");
                references.insert(id, hash.clone());
                if needs_mime {
                    let view = self
                        .mime_view(
                            &hash,
                            id,
                            super::mime_parts::Fetch {
                                text: args.fetch_text_body_values == Some(true),
                                html: args.fetch_html_body_values == Some(true),
                                all: args.fetch_all_body_values == Some(true),
                                max: args.max_body_value_bytes.unwrap_or(0),
                            },
                        )
                        .await?;
                    object.insert("bodyStructure".into(), view.structure);
                    object.insert("textBody".into(), json!(view.text));
                    object.insert("htmlBody".into(), json!(view.html));
                    object.insert("attachments".into(), json!(view.attachments));
                    object.insert("bodyValues".into(), Value::Object(view.values));
                }
                object.insert("id".into(), json!(id));
                object.insert("blobId".into(), json!(raw_blob_id(id)));
                object.insert("threadId".into(), json!(r.get::<Uuid, _>("thread_id")));
                object.insert("mailboxIds".into(), r.get("mailboxes"));
                object.insert("keywords".into(), r.get("keywords"));
                object.insert("size".into(), json!(r.get::<i64, _>("size")));
                object.insert(
                    "receivedAt".into(),
                    json!(received.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)),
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
                if let Some(values) = object.get_mut("bodyValues").and_then(Value::as_object_mut) {
                    values.retain(|id, _| selected.contains(id));
                    for value in values.values_mut() {
                        if let Some(text) = value["value"].as_str() {
                            let max = args
                                .max_body_value_bytes
                                .filter(|n| *n > 0)
                                .unwrap_or(65536)
                                .min(65536);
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
                if needs_mime {
                    if let Some(structure) = object.get_mut("bodyStructure") {
                        *structure =
                            super::mime_parts::project(structure, args.body_properties.as_deref());
                    }
                    for field in ["textBody", "htmlBody", "attachments"] {
                        if let Some(parts) = object.get_mut(field).and_then(Value::as_array_mut) {
                            for part in parts {
                                *part = super::mime_parts::project(
                                    part,
                                    args.body_properties.as_deref(),
                                );
                            }
                        }
                    }
                }
                converted.push(parsed);
            }
            tx = self.pool.begin().await?;
            self.lock_account(&mut tx, actor, args.account_id, false)
                .await?;
            if needs_mime {
                let live = sqlx::query(
                    "SELECT id,blob_hash FROM engine_emails WHERE account_id=$1 AND id=ANY($2)",
                )
                .bind(args.account_id)
                .bind(references.keys().copied().collect::<Vec<_>>())
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .map(|r| (r.get::<Uuid, _>("id"), r.get::<String, _>("blob_hash")))
                .collect::<BTreeMap<_, _>>();
                converted.retain(|v| {
                    v["id"]
                        .as_str()
                        .and_then(|s| Uuid::parse_str(s).ok())
                        .is_some_and(|id| {
                            live.get(&id)
                                .is_some_and(|hash| Some(hash) == references.get(&id))
                        })
                });
            }
            converted
        };
        if kind == "Email"
            && args
                .properties
                .as_ref()
                .is_some_and(|p| p.iter().any(|s| s == "kurrierReplyContext"))
        {
            let ids = objects
                .iter()
                .filter_map(|v| v["id"].as_str().and_then(|s| Uuid::parse_str(s).ok()))
                .collect::<Vec<_>>();
            let contexts = self
                .draft_context_projections(&mut tx, args.account_id, &ids)
                .await?;
            for object in &mut objects {
                let id = object["id"].as_str().and_then(|s| Uuid::parse_str(s).ok());
                object["kurrierReplyContext"] = id
                    .and_then(|id| contexts.get(&id))
                    .cloned()
                    .unwrap_or(Value::Null);
            }
        }
        let mut list = Vec::new();
        let mut not_found = Vec::new();
        let allowed = if kind == "Mailbox" {
            MAILBOX_PROPERTIES
        } else {
            EMAIL_PROPERTIES
        };
        if let Some(ids) = &args.ids {
            let mut emitted = BTreeSet::new();
            for id in ids {
                if !emitted.insert(id) {
                    continue;
                }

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
        if kind == "Email" && args.properties.is_none() {
            for value in &mut list {
                value
                    .as_object_mut()
                    .expect("Email object")
                    .remove("bodyStructure");
                value
                    .as_object_mut()
                    .expect("Email object")
                    .remove("headers");
            }
        }
        tx.commit().await?;
        Ok(
            json!({"accountId":args.account_id,"state":state(args.account_id,kind,at),"list":list,"notFound":not_found}),
        )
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
        let thread = self
            .insert_email(
                tx,
                account,
                super::compose::NewEmail {
                    id,
                    thread: None,
                    hash,
                    size,
                    parsed: metadata,
                    keywords: json!(item.keywords),
                    folders,
                },
            )
            .await?;
        let received = item.received_at.unwrap_or_else(chrono::Utc::now);
        sqlx::query("UPDATE engine_emails SET received_at=$1 WHERE id=$2 AND account_id=$3")
            .bind(received)
            .bind(id)
            .bind(account)
            .execute(&mut **tx)
            .await?;
        self.record_mail_audit(tx, actor, "email.import", id)
            .await?;
        Ok(json!({"id":id,"blobId":raw_blob_id(id),"threadId":thread,"size":size}))
    }
}
