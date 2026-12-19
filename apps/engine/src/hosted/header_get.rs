//! Bounded MIME and canonical header reads. Summaries remain in mail::mail_get.
use super::{
    blob_route::Route,
    content::raw_blob_id,
    error::{ApiError, ApiResult},
    header_projection::{self, Block},
    mail::{EMAIL_PROPERTIES, GetArgs, current, state},
    mime_parts::{self, Fetch},
    store::{Actor, Kernel},
};
use serde_json::{Map, Value, json};
use sqlx::Row;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use uuid::Uuid;

fn project(
    raw: &[u8],
    mut parsed: Value,
    id: Uuid,
    args: &GetArgs,
    work: &mut crate::mime::WorkBudget,
) -> ApiResult<Value> {
    let fields = args.properties.clone().unwrap_or_else(|| {
        EMAIL_PROPERTIES
            .iter()
            .filter(|s| !matches!(**s, "bodyStructure" | "headers" | "kurrierReplyContext"))
            .map(|s| (*s).to_string())
            .collect()
    });
    let object = parsed.as_object_mut().ok_or_else(ApiError::unavailable)?;
    if args.needs_mime() {
        let mail = crate::mime::parse_budgeted(raw, work).map_err(mime_parts::parse_error)?;
        let view = mime_parts::inspect_projected(
            &mail,
            &Route::email(id),
            Fetch {
                text: args.fetch_text_body_values == Some(true),
                html: args.fetch_html_body_values == Some(true),
                all: args.fetch_all_body_values == Some(true),
                max: args.max_body_value_bytes.unwrap_or(0),
            },
            args.body_properties.as_deref(),
            work,
        )?;
        object.insert("bodyStructure".into(), view.structure);
        object.insert("textBody".into(), Value::Array(view.text));
        object.insert("htmlBody".into(), Value::Array(view.html));
        object.insert("attachments".into(), Value::Array(view.attachments));
        object.insert("bodyValues".into(), Value::Object(view.values));
    }
    if header_projection::requested(Some(&fields)) {
        let block = Block::parse(raw, work)?;
        block.append(object, &fields, work)?;
    }
    object.retain(|key, _| key == "id" || fields.contains(key));
    Ok(parsed)
}
impl Kernel {
    pub(super) async fn mail_get_headers(&self, actor: &Actor, args: GetArgs) -> ApiResult<Value> {
        let ids = args.ids.as_ref().ok_or_else(ApiError::invalid)?;
        let parsed_ids = ids
            .iter()
            .filter_map(|s| Uuid::parse_str(s).ok().filter(|id| id.to_string() == *s))
            .collect::<Vec<_>>();
        let account = args.account_id;
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, account, false).await?;
        let at = match args.initial_state {
            Some(at) => at,
            None => current(&mut tx, account, "Email").await?,
        };
        let rows=sqlx::query("SELECT e.*,COALESCE((SELECT jsonb_object_agg(m.folder_id::text,true) FROM engine_memberships m WHERE m.email_id=e.id),'{}'::jsonb) AS mailboxes FROM engine_emails e WHERE e.account_id=$1 AND e.id=ANY($2) ORDER BY e.id").bind(account).bind(&parsed_ids).fetch_all(&mut *tx).await?;
        if rows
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
        let args = Arc::new(args);
        let mut work = crate::mime::WorkBudget::new();
        let mut objects = BTreeMap::new();
        let mut references = BTreeMap::new();
        for row in rows {
            let id: Uuid = row.get("id");
            let hash: String = row.get("blob_hash");
            let expected_size: i64 = row.get("size");
            let mut parsed: Value = row.get("parsed");
            let object = parsed.as_object_mut().ok_or_else(ApiError::unavailable)?;
            for field in ["subject", "messageId", "inReplyTo", "references", "sentAt"] {
                object.entry(field.to_owned()).or_insert(Value::Null);
            }
            object.insert("id".into(), json!(id));
            object.insert("blobId".into(), json!(raw_blob_id(id)));
            object.insert("threadId".into(), json!(row.get::<Uuid, _>("thread_id")));
            object.insert("mailboxIds".into(), row.get("mailboxes"));
            object.insert("keywords".into(), row.get("keywords"));
            object.insert("size".into(), json!(expected_size));
            object.insert(
                "receivedAt".into(),
                json!(
                    row.get::<chrono::DateTime<chrono::Utc>, _>("received_at")
                        .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
                ),
            );
            let lease = Arc::new(
                self.object_slots
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(|_| ApiError::unavailable())?,
            );
            let bytes = self
                .blobs
                .load(&hash, lease.clone())
                .await
                .map_err(|_| ApiError::unavailable())?
                .ok_or_else(ApiError::unavailable)?;
            if bytes.len() as i64 != expected_size {
                return Err(ApiError::unavailable());
            }
            let plan = args.clone();
            let (value, remaining) = tokio::task::spawn_blocking(move || {
                let _lease = lease;
                let mut budget = work;
                let value = project(&bytes, parsed, id, &plan, &mut budget)?;
                Ok::<_, ApiError>((value, budget))
            })
            .await
            .map_err(|_| ApiError::unavailable())??;
            work = remaining;
            objects.insert(id.to_string(), value);
            references.insert(id, (hash, expected_size));
        }
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, account, false).await?;
        let live = sqlx::query(
            "SELECT id,blob_hash,size FROM engine_emails WHERE account_id=$1 AND id=ANY($2)",
        )
        .bind(account)
        .bind(references.keys().copied().collect::<Vec<_>>())
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|r| {
            (
                r.get::<Uuid, _>("id"),
                (r.get::<String, _>("blob_hash"), r.get::<i64, _>("size")),
            )
        })
        .collect::<BTreeMap<_, _>>();
        objects.retain(|id, _| {
            Uuid::parse_str(id)
                .ok()
                .is_some_and(|id| live.get(&id) == references.get(&id))
        });
        if args
            .properties
            .as_ref()
            .is_some_and(|p| p.iter().any(|s| s == "kurrierReplyContext"))
        {
            let contexts = self
                .draft_context_projections(&mut tx, account, &parsed_ids)
                .await?;
            for (id, value) in &mut objects {
                value["kurrierReplyContext"] = Uuid::parse_str(id)
                    .ok()
                    .and_then(|id| contexts.get(&id))
                    .cloned()
                    .unwrap_or(Value::Null);
            }
        }
        let mut emitted = BTreeSet::new();
        let mut list = Vec::new();
        let mut not_found = Vec::new();
        for id in args.ids.as_ref().expect("validated ids") {
            if !emitted.insert(id) {
                continue;
            }
            if let Some(value) = objects.remove(id) {
                list.push(value);
            } else if !args.all {
                not_found.push(json!(id));
            }
        }
        tx.commit().await?;
        Ok(Value::Object(Map::from_iter([
            ("accountId".into(), json!(account)),
            ("state".into(), json!(state(account, "Email", at))),
            ("list".into(), Value::Array(list)),
            ("notFound".into(), Value::Array(not_found)),
        ])))
    }
}
