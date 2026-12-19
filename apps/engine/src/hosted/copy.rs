//! Cross-account metadata copy with separately committed, replayable cleanup.
use super::{
    compose::{Intent, NewEmail, Tx},
    content::raw_blob_id,
    error::{ApiError, ApiResult},
    mail::{current, decode_state, keywords, state},
    store::{Actor, Kernel},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::Row;
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Args {
    from_account_id: Uuid,
    account_id: Uuid,
    if_from_in_state: Option<String>,
    if_in_state: Option<String>,
    create: BTreeMap<String, Value>,
    #[serde(default)]
    on_success_destroy_original: bool,
    destroy_from_if_in_state: Option<String>,
    kurrier_client_mutation_id: Option<Uuid>,
}

#[cfg(test)]
#[path = "copy_tests.rs"]
mod tests;
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Phase {
    CopyCommitted,
    Complete,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum CleanupError {
    AccountNotFound,
    Forbidden,
    StateMismatch,
    ServerFail,
}
#[derive(Serialize, Deserialize)]
enum ReplyName {
    #[serde(rename = "Email/set")]
    Set,
    #[serde(rename = "error")]
    Error,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    name: ReplyName,
    arguments: Value,
}
impl Reply {
    fn failure(code: CleanupError) -> Self {
        Self {
            name: ReplyName::Error,
            arguments: json!({"type":code}),
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Original {
    id: Uuid,
    hash: String,
    copies: Vec<Uuid>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Journal {
    operation: String,
    version: u8,
    phase: Phase,
    from_account_id: Uuid,
    account_id: Uuid,
    copy: Value,
    originals: Vec<Original>,
    destroy_guard: Option<String>,
    implicit: Option<Reply>,
}
struct Work {
    intent: Option<Intent>,
    journal: Journal,
}
fn invalid_fields(fields: Vec<String>) -> Value {
    json!({"type":"invalidProperties","properties":fields})
}
fn canonical_id(value: &str) -> bool {
    Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
}
fn invalid_field(field: &str) -> Value {
    invalid_fields(vec![field.into()])
}
fn nullable_map(value: Map<String, Value>) -> Value {
    if value.is_empty() {
        Value::Null
    } else {
        Value::Object(value)
    }
}
fn matches_state(wanted: Option<&str>, account: Uuid, actual: i64) -> bool {
    wanted.is_none_or(|v| decode_state(v, account, "Email").ok() == Some(actual))
}
fn unpack(value: Value, from: Uuid, target: Uuid) -> ApiResult<Journal> {
    let record: Journal = serde_json::from_value(value).map_err(|_| ApiError::unavailable())?;
    if record.operation != "Email/copy"
        || record.version != 1
        || record.from_account_id != from
        || record.account_id != target
    {
        return Err(ApiError::unavailable());
    }
    Ok(record)
}
impl Kernel {
    pub async fn email_copy(&self, actor: &Actor, arguments: Value) -> ApiResult<Value> {
        let mut work = self.copy_start(actor, arguments).await?;
        if work.journal.phase == Phase::CopyCommitted {
            match self.copy_cleanup(actor, &work).await {
                Ok(record) => work.journal = record,
                Err(_) => {
                    // Phase1 already committed. Preserve its receipt even if
                    // cleanup/storage acknowledgement is uncertain.
                    work.journal.implicit = Some(Reply::failure(CleanupError::ServerFail));
                }
            }
        }
        Ok(json!({"copy":work.journal.copy,"implicit":work.journal.implicit}))
    }
    async fn copy_start(&self, actor: &Actor, arguments: Value) -> ApiResult<Work> {
        let args: Args =
            serde_json::from_value(arguments.clone()).map_err(|_| ApiError::invalid())?;
        if args.account_id == args.from_account_id
            || arguments["accountId"].as_str() != Some(&args.account_id.to_string())
            || arguments["fromAccountId"].as_str() != Some(&args.from_account_id.to_string())
            || args.create.len() > 100
            || args
                .create
                .keys()
                .any(|k| !super::creation_ids::valid_id(k))
        {
            return Err(ApiError::invalid());
        }
        let intent = args
            .kurrier_client_mutation_id
            .map(|id| Intent::new(args.account_id, id, "Email/copy", &arguments))
            .transpose()?;
        let mut tx = self.pool.begin().await?;
        // Always take the tenant write lock first, avoiding share-to-write
        // upgrades when two copies run in opposite directions.
        if let Err(error) = self
            .lock_account(&mut tx, actor, args.account_id, true)
            .await
        {
            if error.status < 500 {
                self.copy_deny_pending(&mut tx, actor, intent.as_ref(), args.from_account_id)
                    .await?;
                tx.commit().await?;
            }
            return Err(error);
        }
        if let Err(error) = self
            .lock_account(&mut tx, actor, args.from_account_id, false)
            .await
        {
            if error.status < 500 {
                self.copy_deny_pending(&mut tx, actor, intent.as_ref(), args.from_account_id)
                    .await?;
                tx.commit().await?;
            }
            return Err(if error.code == "notFound" {
                ApiError {
                    status: 404,
                    code: "fromAccountNotFound",
                }
            } else {
                error
            });
        }
        if let Some(ref intent) = intent
            && let Some(value) = self.replay_mail(&mut tx, actor, intent).await?
        {
            let journal = unpack(value, args.from_account_id, args.account_id)?;
            tx.commit().await?;
            return Ok(Work {
                intent: Some(Intent {
                    account: intent.account,
                    id: intent.id,
                    fingerprint: intent.fingerprint.clone(),
                }),
                journal,
            });
        }
        let from = current(&mut tx, args.from_account_id, "Email").await?;
        let before = current(&mut tx, args.account_id, "Email").await?;
        if !matches_state(args.if_from_in_state.as_deref(), args.from_account_id, from)
            || !matches_state(args.if_in_state.as_deref(), args.account_id, before)
        {
            return Err(ApiError {
                status: 409,
                code: "stateMismatch",
            });
        }
        let mut created = Map::new();
        let mut failed = Map::new();
        let mut originals = BTreeMap::<Uuid, Original>::new();
        for (key, item) in args.create {
            match self
                .copy_one(&mut tx, actor, args.from_account_id, args.account_id, item)
                .await?
            {
                Ok((response, original)) => {
                    originals
                        .entry(original.id)
                        .and_modify(|v| v.copies.extend(&original.copies))
                        .or_insert(original);
                    created.insert(key, response);
                }
                Err(error) => {
                    failed.insert(key, error);
                }
            }
        }
        let after = current(&mut tx, args.account_id, "Email").await?;
        let journal = Journal {
            operation: "Email/copy".into(),
            version: 1,
            phase: if args.on_success_destroy_original && !originals.is_empty() {
                Phase::CopyCommitted
            } else {
                Phase::Complete
            },
            from_account_id: args.from_account_id,
            account_id: args.account_id,
            copy: json!({"fromAccountId":args.from_account_id,"accountId":args.account_id,"oldState":state(args.account_id,"Email",before),"newState":state(args.account_id,"Email",after),"created":nullable_map(created),"notCreated":nullable_map(failed)}),
            originals: originals.into_values().collect(),
            destroy_guard: args.destroy_from_if_in_state,
            implicit: None,
        };
        if let Some(ref intent) = intent {
            self.finish_mail(
                &mut tx,
                actor,
                intent,
                &serde_json::to_value(&journal).map_err(|_| ApiError::unavailable())?,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(Work { intent, journal })
    }
    async fn copy_deny_pending(
        &self,
        tx: &mut Tx<'_>,
        actor: &Actor,
        intent: Option<&Intent>,
        from: Uuid,
    ) -> ApiResult<()> {
        let Some(intent) = intent else {
            return Ok(());
        };
        // A verified actor may close their exact pending operation receipt even
        // without mailbox rights. Never return its metadata or inspect mail.
        let tenant: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM engine_tenants WHERE id=$1 AND application=$2 FOR UPDATE",
        )
        .bind(actor.tenant)
        .bind(&self.application)
        .fetch_optional(&mut **tx)
        .await?;
        if tenant.is_none() {
            return Ok(());
        }
        let value:Option<Value>=sqlx::query_scalar("SELECT result FROM engine_mail_mutations WHERE account_id=$1 AND tenant_id=$2 AND principal_id=$3 AND mutation_id=$4 AND fingerprint=$5 FOR UPDATE").bind(intent.account).bind(actor.tenant).bind(actor.principal).bind(intent.id).bind(&intent.fingerprint).fetch_optional(&mut **tx).await?;
        let Some(value) = value else {
            return Ok(());
        };
        let record = unpack(value, from, intent.account)?;
        if record.phase == Phase::Complete {
            return Ok(());
        }
        let record = Journal {
            phase: Phase::Complete,
            implicit: Some(Reply::failure(CleanupError::Forbidden)),
            ..record
        };
        self.copy_store_receipt(tx, actor, intent, &record).await
    }
    async fn copy_store_receipt(
        &self,
        tx: &mut Tx<'_>,
        actor: &Actor,
        intent: &Intent,
        record: &Journal,
    ) -> ApiResult<()> {
        let result=sqlx::query("UPDATE engine_mail_mutations SET result=$1 WHERE account_id=$2 AND tenant_id=$3 AND principal_id=$4 AND mutation_id=$5 AND fingerprint=$6").bind(serde_json::to_value(record).map_err(|_|ApiError::unavailable())?).bind(intent.account).bind(actor.tenant).bind(actor.principal).bind(intent.id).bind(&intent.fingerprint).execute(&mut **tx).await?;
        if result.rows_affected() != 1 {
            return Err(ApiError::unavailable());
        }
        Ok(())
    }
    async fn copy_one(
        &self,
        tx: &mut Tx<'_>,
        actor: &Actor,
        from: Uuid,
        target: Uuid,
        item: Value,
    ) -> ApiResult<Result<(Value, Original), Value>> {
        let Some(object) = item.as_object() else {
            return Ok(Err(invalid_field("id")));
        };
        let unknown = object
            .keys()
            .filter(|k| !["id", "mailboxIds", "keywords", "receivedAt"].contains(&k.as_str()))
            .cloned()
            .collect::<Vec<_>>();
        if !unknown.is_empty() {
            return Ok(Err(invalid_fields(unknown)));
        }
        let Some(id) = object.get("id").and_then(Value::as_str) else {
            return Ok(Err(invalid_field("id")));
        };
        let Ok(id) = Uuid::parse_str(id) else {
            return Ok(Err(json!({"type":"notFound"})));
        };
        if object["id"].as_str() != Some(&id.to_string()) {
            return Ok(Err(json!({"type":"notFound"})));
        }
        let Some(folders) = object
            .get("mailboxIds")
            .and_then(|v| serde_json::from_value::<BTreeMap<Uuid, bool>>(v.clone()).ok())
        else {
            return Ok(Err(invalid_field("mailboxIds")));
        };
        if folders.is_empty() || folders.len() > 100 || folders.values().any(|v| !v) {
            return Ok(Err(invalid_field("mailboxIds")));
        }
        if object["mailboxIds"]
            .as_object()
            .is_none_or(|m| m.keys().any(|id| !canonical_id(id)))
        {
            return Ok(Err(invalid_field("mailboxIds")));
        }
        let override_keywords = if let Some(value) = object.get("keywords") {
            let Ok(value) = serde_json::from_value::<BTreeMap<String, bool>>(value.clone()) else {
                return Ok(Err(invalid_field("keywords")));
            };
            if keywords(&value).is_err() {
                return Ok(Err(invalid_field("keywords")));
            }
            Some(json!(value))
        } else {
            None
        };
        let override_date = if let Some(value) = object.get("receivedAt") {
            let Some(text) = value.as_str().filter(|v| {
                v.len() <= 40 && v.ends_with('Z') && v.as_bytes().get(10) == Some(&b'T')
            }) else {
                return Ok(Err(invalid_field("receivedAt")));
            };
            // Chrono retains only nanoseconds. Reject finer original digits
            // before parsing can silently discard them; exact zero tails stay.
            if text.split_once('.').is_some_and(|(_, tail)| {
                tail.bytes()
                    .take_while(u8::is_ascii_digit)
                    .skip(6)
                    .any(|b| b != b'0')
            }) {
                return Ok(Err(invalid_field("receivedAt")));
            }
            let Ok(date) = DateTime::parse_from_rfc3339(text) else {
                return Ok(Err(invalid_field("receivedAt")));
            };
            let nanos = date.timestamp_subsec_nanos();
            if nanos >= 1_000_000_000 || nanos % 1000 != 0 || text.contains('.') && nanos == 0 {
                return Ok(Err(invalid_field("receivedAt")));
            }
            Some(date.with_timezone(&Utc))
        } else {
            None
        };
        let folders = folders.into_keys().collect::<Vec<_>>();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM engine_folders WHERE account_id=$1 AND id=ANY($2)",
        )
        .bind(target)
        .bind(&folders)
        .fetch_one(&mut **tx)
        .await?;
        if count != folders.len() as i64 {
            return Ok(Err(invalid_field("mailboxIds")));
        }
        let Some(row)=sqlx::query("SELECT blob_hash,size,parsed,keywords,received_at,header_cache_format,header_operational_facts,sent_at_sort_seconds,sent_at_sort_nanos FROM engine_emails WHERE id=$1 AND account_id=$2").bind(id).bind(from).fetch_optional(&mut **tx).await? else {return Ok(Err(json!({"type":"notFound"})));};
        let copy = Uuid::new_v4();
        let hash: String = row.get("blob_hash");
        let size: i64 = row.get("size");
        let date = override_date.unwrap_or_else(|| row.get::<DateTime<Utc>, _>("received_at"));
        let thread = self
            .insert_email(
                tx,
                target,
                NewEmail {
                    id: copy,
                    thread: None,
                    hash: hash.clone(),
                    size,
                    parsed: super::header_cache::Write::copied(&row),
                    keywords: override_keywords.unwrap_or_else(|| row.get("keywords")),
                    folders,
                },
            )
            .await?;
        sqlx::query("UPDATE engine_emails SET received_at=$1 WHERE id=$2 AND account_id=$3")
            .bind(date)
            .bind(copy)
            .bind(target)
            .execute(&mut **tx)
            .await?;
        self.record_mail_audit(tx, actor, "email.copy", copy)
            .await?;
        Ok(Ok((
            json!({"id":copy,"blobId":raw_blob_id(copy),"threadId":thread,"size":size}),
            Original {
                id,
                hash,
                copies: vec![copy],
            },
        )))
    }
    async fn copy_cleanup(&self, actor: &Actor, work: &Work) -> ApiResult<Journal> {
        let mut tx = self.pool.begin().await?;
        // This scoped operation receipt must be finishable even after access
        // was revoked. It is not authority to read or mutate any mailbox.
        let exists: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM engine_tenants WHERE id=$1 AND application=$2 FOR UPDATE",
        )
        .bind(actor.tenant)
        .bind(&self.application)
        .fetch_optional(&mut *tx)
        .await?;
        if exists.is_none() {
            return Err(ApiError::unavailable());
        }
        let mut record = if let Some(intent) = &work.intent {
            let row=sqlx::query("SELECT fingerprint,result FROM engine_mail_mutations WHERE account_id=$1 AND tenant_id=$2 AND principal_id=$3 AND mutation_id=$4 FOR UPDATE").bind(intent.account).bind(actor.tenant).bind(actor.principal).bind(intent.id).fetch_one(&mut *tx).await?;
            if row.get::<String, _>("fingerprint") != intent.fingerprint {
                return Err(ApiError::unavailable());
            }
            unpack(
                row.get("result"),
                work.journal.from_account_id,
                work.journal.account_id,
            )?
        } else {
            unpack(
                serde_json::to_value(&work.journal).map_err(|_| ApiError::unavailable())?,
                work.journal.from_account_id,
                work.journal.account_id,
            )?
        };
        if record.phase == Phase::Complete {
            tx.commit().await?;
            return Ok(record);
        }
        let permission = match self
            .lock_account(&mut tx, actor, record.account_id, true)
            .await
        {
            Ok(()) => match self
                .lock_account(&mut tx, actor, record.from_account_id, true)
                .await
            {
                Ok(()) => None,
                Err(e) if e.status < 500 => Some(if e.code == "notFound" {
                    CleanupError::AccountNotFound
                } else {
                    CleanupError::Forbidden
                }),
                Err(e) => return Err(e),
            },
            Err(e) if e.status < 500 => Some(CleanupError::Forbidden),
            Err(e) => return Err(e),
        };
        record.implicit = Some(if let Some(error) = permission {
            Reply::failure(error)
        } else {
            self.copy_destroy(&mut tx, actor, &record).await?
        });
        record.phase = Phase::Complete;
        if let Some(intent) = &work.intent {
            self.copy_store_receipt(&mut tx, actor, intent, &record)
                .await?;
        }
        tx.commit().await?;
        Ok(record)
    }
    async fn copy_destroy(
        &self,
        tx: &mut Tx<'_>,
        actor: &Actor,
        record: &Journal,
    ) -> ApiResult<Reply> {
        let before = current(tx, record.from_account_id, "Email").await?;
        if !matches_state(
            record.destroy_guard.as_deref(),
            record.from_account_id,
            before,
        ) {
            return Ok(Reply::failure(CleanupError::StateMismatch));
        }
        let mut destroyed = Vec::new();
        let mut failed = Map::new();
        for original in &record.originals {
            let hash: Option<String> = sqlx::query_scalar(
                "SELECT blob_hash FROM engine_emails WHERE id=$1 AND account_id=$2",
            )
            .bind(original.id)
            .bind(record.from_account_id)
            .fetch_optional(&mut **tx)
            .await?;
            let live:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM engine_emails WHERE account_id=$1 AND id=ANY($2) AND blob_hash=$3)").bind(record.account_id).bind(&original.copies).bind(&original.hash).fetch_one(&mut **tx).await?;
            let code = if hash.is_none() {
                Some("notFound")
            } else if !live || hash.as_ref() != Some(&original.hash) {
                Some("forbidden")
            } else {
                None
            };
            if let Some(code) = code {
                failed.insert(original.id.to_string(), json!({"type":code}));
            } else {
                self.destroy_email(tx, actor, record.from_account_id, original.id)
                    .await?;
                destroyed.push(original.id);
            }
        }
        let after = current(tx, record.from_account_id, "Email").await?;
        Ok(Reply {
            name: ReplyName::Set,
            arguments: json!({"accountId":record.from_account_id,"oldState":state(record.from_account_id,"Email",before),"newState":state(record.from_account_id,"Email",after),"created":null,"notCreated":null,"updated":null,"notUpdated":null,"destroyed":if destroyed.is_empty(){Value::Null}else{json!(destroyed)},"notDestroyed":nullable_map(failed)}),
        })
    }
}
