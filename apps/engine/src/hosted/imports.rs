//! Individually validated imports, one guarded final transaction, no replay path.
use super::{
    compose::{NewEmail, Tx},
    content::raw_blob_id,
    error::{ApiError, ApiResult},
    get,
    header_cache::Write,
    mail::{current, decode_state, keywords, state},
    store::{Actor, Kernel},
};
use chrono::{DateTime, Datelike, Utc};
use serde_json::{Map, Value, json};
use sqlx::{Acquire, Row};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use uuid::Uuid;

struct Args {
    account: Uuid,
    guard: Option<String>,
    emails: Map<String, Value>,
}
struct Item {
    upload: Uuid,
    folders: Vec<Uuid>,
    keywords: BTreeMap<String, bool>,
    received: Option<DateTime<Utc>>,
}
#[derive(Clone, PartialEq, Eq)]
struct Source {
    hash: String,
    size: i64,
}
struct Candidate {
    key: String,
    item: Item,
    source: Source,
}
struct Prepared {
    key: String,
    item: Item,
    source: Source,
    metadata: Write,
    received: Option<DateTime<Utc>>,
}
enum Preparation {
    Ready(Vec<Prepared>),
    Invalid(Vec<String>),
}
fn prepare_hash(
    bytes: &[u8],
    candidates: Vec<Candidate>,
    work: &mut crate::mime::WorkBudget,
) -> ApiResult<Preparation> {
    let (metadata, received) = match Write::import(bytes, work) {
        Ok(value) => value,
        Err(error) if matches!(error.code, "invalidEmail" | "invalidData") => {
            return Ok(Preparation::Invalid(
                candidates.into_iter().map(|c| c.key).collect(),
            ));
        }
        Err(error) => return Err(error),
    };
    let ready = candidates
        .into_iter()
        .map(|candidate| {
            Ok(Prepared {
                key: candidate.key,
                item: candidate.item,
                source: candidate.source,
                metadata: metadata.import_clone(work)?,
                received,
            })
        })
        .collect::<ApiResult<Vec<_>>>()?;
    Ok(Preparation::Ready(ready))
}
fn large() -> ApiError {
    ApiError {
        status: 413,
        code: "tooLarge",
    }
}
fn invalid(fields: Vec<&str>) -> Value {
    if fields.is_empty() {
        json!({"type":"invalidProperties"})
    } else {
        json!({"type":"invalidProperties","properties":fields})
    }
}
fn empty_map(value: Map<String, Value>) -> Value {
    if value.is_empty() {
        Value::Null
    } else {
        Value::Object(value)
    }
}
fn args(value: Value) -> ApiResult<Args> {
    let Value::Object(mut object) = value else {
        return Err(ApiError::invalid());
    };
    if object
        .keys()
        .any(|k| !["accountId", "emails", "ifInState"].contains(&k.as_str()))
    {
        return Err(ApiError::invalid());
    }
    let Some(Value::String(account)) = object.remove("accountId") else {
        return Err(ApiError::invalid());
    };
    if !super::creation_ids::valid_id(&account) {
        return Err(ApiError::invalid());
    }
    let Some(Value::Object(emails)) = object.remove("emails") else {
        return Err(ApiError::invalid());
    };
    if emails.keys().any(|key| !super::creation_ids::valid_id(key)) {
        return Err(ApiError::invalid());
    }
    if emails.len() > 100 {
        return Err(get::count_error());
    }
    let guard = match object.remove("ifInState") {
        None | Some(Value::Null) => None,
        Some(Value::String(v)) if v.len() <= 2048 => Some(v),
        _ => return Err(ApiError::invalid()),
    };
    Ok(Args {
        account: get::native(&account).ok_or_else(ApiError::not_found)?,
        guard,
        emails,
    })
}
fn date(value: &Value) -> Option<DateTime<Utc>> {
    let text = value.as_str()?;
    let spelling = text.trim_start();
    let digits = spelling.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 4 {
        return None;
    }
    // Same lexical decoder as chrono's serde DateTime<Utc>. Keep its spaces,
    // unpadded components, offsets and case extensions; do not use copy's lexer.
    let date: DateTime<Utc> = text.parse().ok()?;
    if !(0..=9999).contains(&date.year()) || date.timestamp_subsec_nanos() >= 1_000_000_000 {
        return None;
    }
    if text.split_once('.').is_some_and(|(_, tail)| {
        tail.bytes()
            .take_while(u8::is_ascii_digit)
            .skip(6)
            .any(|b| b != b'0')
    }) {
        return None;
    }
    Some(date)
}
fn item(value: Value, created: &Map<String, Value>) -> Result<Item, Value> {
    let Value::Object(mut object) = value else {
        return Err(invalid(vec![]));
    };
    let unknown = object
        .keys()
        .any(|k| !["blobId", "mailboxIds", "keywords", "receivedAt"].contains(&k.as_str()));
    let mut fields = Vec::new();
    let upload = object.remove("blobId").and_then(|v| {
        v.as_str().and_then(|s| {
            super::creation_ids::valid_id(s)
                .then_some(s)
                .and_then(|s| s.strip_prefix("u_"))
                .and_then(get::native)
        })
    });
    if upload.is_none() {
        fields.push("blobId");
    }
    let folders = object.remove("mailboxIds").and_then(|v| {
        let Value::Object(values) = v else {
            return None;
        };
        if values.is_empty()
            || values.len() > 100
            || values.values().any(|v| v != &Value::Bool(true))
        {
            return None;
        }
        let mut result = BTreeSet::new();
        for key in values.keys() {
            let resolved = super::creation_ids::resolve(key, created);
            if !result.insert(get::native(&resolved)?) {
                return None;
            }
        }
        Some(result.into_iter().collect())
    });
    if folders.is_none() {
        fields.push("mailboxIds");
    }
    let words = match object.remove("keywords") {
        None => Some(BTreeMap::new()),
        Some(Value::Object(values)) if values.len() <= 64 => {
            if values.values().any(|v| v != &Value::Bool(true)) {
                None
            } else {
                let words = values.into_iter().map(|(key, _)| (key, true)).collect();
                keywords(&words).ok().map(|_| words)
            }
        }
        _ => None,
    };
    if words.is_none() {
        fields.push("keywords");
    }
    let received = match object.remove("receivedAt") {
        None => Some(None),
        Some(value) => date(&value).map(Some),
    };
    if received.is_none() {
        fields.push("receivedAt");
    }
    if unknown || !fields.is_empty() {
        return Err(invalid(fields));
    }
    Ok(Item {
        upload: upload.expect("validated"),
        folders: folders.expect("validated"),
        keywords: words.expect("validated"),
        received: received.expect("validated"),
    })
}
async fn source(
    tx: &mut Tx<'_>,
    actor: &Actor,
    account: Uuid,
    upload: Uuid,
    locking: bool,
) -> ApiResult<Option<Source>> {
    let query = if locking {
        "SELECT blob_hash,size FROM engine_uploads WHERE id=$1 AND account_id=$2 AND tenant_id=$3 AND principal_id=$4 AND expires_at>clock_timestamp() FOR SHARE"
    } else {
        "SELECT blob_hash,size FROM engine_uploads WHERE id=$1 AND account_id=$2 AND tenant_id=$3 AND principal_id=$4 AND expires_at>clock_timestamp()"
    };
    let row = sqlx::query(query)
        .bind(upload)
        .bind(account)
        .bind(actor.tenant)
        .bind(actor.principal)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(row) = row else { return Ok(None) };
    let value = Source {
        hash: row.get("blob_hash"),
        size: row.get("size"),
    };
    if value.size < 0 || crate::blob::validate(&value.hash, None).is_err() {
        return Err(ApiError::unavailable());
    }
    Ok(Some(value))
}
async fn folders(
    tx: &mut Tx<'_>,
    account: Uuid,
    folders: &[Uuid],
    locking: bool,
) -> ApiResult<bool> {
    let query = if locking {
        "SELECT id FROM engine_folders WHERE account_id=$1 AND id=ANY($2) FOR SHARE"
    } else {
        "SELECT id FROM engine_folders WHERE account_id=$1 AND id=ANY($2)"
    };
    let found = sqlx::query_scalar::<_, Uuid>(query)
        .bind(account)
        .bind(folders)
        .fetch_all(&mut **tx)
        .await?;
    Ok(found.len() == folders.len())
}
fn guard(wanted: Option<&str>, account: Uuid, at: i64) -> ApiResult<()> {
    if wanted.is_some_and(|value| decode_state(value, account, "Email").ok() != Some(at)) {
        Err(ApiError {
            status: 409,
            code: "stateMismatch",
        })
    } else {
        Ok(())
    }
}
impl Kernel {
    /// Direct kernel callers have no Request creation map; same owning path.
    pub async fn mail_import(&self, actor: &Actor, value: Value) -> ApiResult<Value> {
        self.mail_import_references(actor, value, &Map::new()).await
    }
    pub(super) async fn mail_import_references(
        &self,
        actor: &Actor,
        value: Value,
        created_ids: &Map<String, Value>,
    ) -> ApiResult<Value> {
        let args = args(value)?;
        let mut initial = self.pool.begin().await?;
        self.lock_account(&mut initial, actor, args.account, true)
            .await?;
        guard(
            args.guard.as_deref(),
            args.account,
            current(&mut initial, args.account, "Email").await?,
        )?;
        let mut work = crate::mime::WorkBudget::new();
        super::header_projection::charge_serialized(&args.emails, &mut work)?;
        let mut errors = Map::new();
        let mut candidates = Vec::new();
        let mut hashes = BTreeMap::<String, i64>::new();
        let mut source_bytes = 0usize;
        for (key, value) in args.emails {
            let item = match item(value, created_ids) {
                Ok(item) => item,
                Err(error) => {
                    errors.insert(key, error);
                    continue;
                }
            };
            if !folders(&mut initial, args.account, &item.folders, false).await? {
                errors.insert(key, invalid(vec!["mailboxIds"]));
                continue;
            }
            let Some(source) =
                source(&mut initial, actor, args.account, item.upload, false).await?
            else {
                errors.insert(key, invalid(vec!["blobId"]));
                continue;
            };
            if source.size > crate::blob::MAX_BLOB as i64 {
                errors.insert(key, json!({"type":"tooLarge"}));
                continue;
            }
            if let Some(old) = hashes.insert(source.hash.clone(), source.size) {
                if old != source.size {
                    return Err(ApiError::unavailable());
                }
            } else {
                source_bytes = source_bytes
                    .checked_add(source.size as usize)
                    .filter(|n| *n <= crate::blob::MAX_BLOB)
                    .ok_or_else(large)?;
            }
            candidates.push(Candidate { key, item, source });
        }
        // Fixed-size source records and temporary hash keys are bounded before
        // their retained copies feed the asynchronous preparation phase.
        work.charge(candidates.len() * 256 + hashes.len() * 64)
            .map_err(super::mime_parts::parse_error)?;
        initial.commit().await?;
        let mut grouped = BTreeMap::<String, Vec<Candidate>>::new();
        for candidate in candidates {
            grouped
                .entry(candidate.source.hash.clone())
                .or_default()
                .push(candidate);
        }
        let mut prepared = Vec::new();
        for (hash, size) in hashes {
            let candidates = grouped.remove(&hash).expect("authorized source group");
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
            // Registered-size admission is not a remaining-byte storage port.
            // Detect corrupt size immediately and perform NO subsequent loads.
            if bytes.len() as i64 != size {
                return Err(ApiError::unavailable());
            }
            let (parsed, next) = tokio::task::spawn_blocking(move || {
                // Includes all budget scans and retained metadata clones. The
                // lease stays here if the awaiting caller is cancelled.
                let _lease = lease;
                let parsed = prepare_hash(&bytes, candidates, &mut work);
                (parsed, work)
            })
            .await
            .map_err(|_| ApiError::unavailable())?;
            work = next;
            match parsed? {
                Preparation::Ready(mut values) => prepared.append(&mut values),
                Preparation::Invalid(keys) => {
                    for key in keys {
                        errors.insert(key, json!({"type":"invalidEmail"}));
                    }
                }
            }
        }
        // Hash-based I/O deduplication must not alter the established native
        // creation-key write order used by immutable thread assignment.
        prepared.sort_by(|a, b| a.key.cmp(&b.key));
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account, true)
            .await?;
        let before = current(&mut tx, args.account, "Email").await?;
        guard(args.guard.as_deref(), args.account, before)?;
        let fallback: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
            .fetch_one(&mut *tx)
            .await?;
        let mut created = Map::new();
        for mut prepared in prepared {
            let key = std::mem::take(&mut prepared.key);
            let mut savepoint = tx.begin().await?;
            match self
                .import_one(&mut savepoint, actor, args.account, prepared, fallback)
                .await?
            {
                Ok(value) => {
                    savepoint.commit().await?;
                    created.insert(key, value);
                }
                Err(error) => {
                    savepoint.rollback().await?;
                    errors.insert(key, error);
                }
            }
        }
        let after = current(&mut tx, args.account, "Email").await?;
        tx.commit().await?;
        Ok(
            json!({"accountId":args.account,"oldState":state(args.account,"Email",before),"newState":state(args.account,"Email",after),"created":empty_map(created),"notCreated":empty_map(errors)}),
        )
    }
    async fn import_one(
        &self,
        tx: &mut Tx<'_>,
        actor: &Actor,
        account: Uuid,
        value: Prepared,
        fallback: DateTime<Utc>,
    ) -> ApiResult<Result<Value, Value>> {
        if source(tx, actor, account, value.item.upload, true)
            .await?
            .as_ref()
            != Some(&value.source)
        {
            return Ok(Err(invalid(vec!["blobId"])));
        }
        if !folders(tx, account, &value.item.folders, true).await? {
            return Ok(Err(invalid(vec!["mailboxIds"])));
        }
        let id = Uuid::new_v4();
        let thread = self
            .insert_email(
                tx,
                account,
                NewEmail {
                    id,
                    thread: None,
                    hash: value.source.hash,
                    size: value.source.size,
                    parsed: value.metadata,
                    keywords: json!(value.item.keywords),
                    folders: value.item.folders,
                },
            )
            .await?;
        let received = value.item.received.or(value.received).unwrap_or(fallback);
        sqlx::query("UPDATE engine_emails SET received_at=$1 WHERE id=$2 AND account_id=$3")
            .bind(received)
            .bind(id)
            .bind(account)
            .execute(&mut **tx)
            .await?;
        self.record_mail_audit(tx, actor, "email.import", id)
            .await?;
        Ok(Ok(
            json!({"id":id,"blobId":raw_blob_id(id),"threadId":thread,"size":value.source.size}),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn valid(folder: Uuid) -> Value {
        json!({"blobId":format!("u_{}",Uuid::new_v4()),"mailboxIds":{folder.to_string():true}})
    }
    #[test]
    fn method_shapes_limits_and_native_accounts_remain_separate_from_item_errors() {
        let account = Uuid::new_v4();
        for value in [
            json!({"accountId":account,"emails":null}),
            json!({"accountId":account,"emails":{},"other":null}),
            json!({"accountId":account,"emails":{"bad key":{}}}),
            json!({"accountId":account,"emails":{},"ifInState":false}),
            json!({"accountId":account,"emails":{},"ifInState":"é".repeat(1025)}),
        ] {
            assert_eq!(args(value).err().unwrap().code, "invalidRequest");
        }
        let mut values = Map::new();
        for n in 0..101 {
            values.insert(n.to_string(), Value::Null);
        }
        assert_eq!(
            args(json!({"accountId":account,"emails":values}))
                .err()
                .unwrap()
                .code,
            "requestTooLarge"
        );
        assert!(args(json!({"accountId":account,"emails":{"bad":null},"ifInState":null})).is_ok());
        assert_eq!(
            args(json!({"accountId":account.to_string().replace('-',""),"emails":{}}))
                .err()
                .unwrap()
                .code,
            "notFound"
        );
    }
    #[test]
    fn item_errors_collect_only_finite_known_properties_and_do_not_rewrite_keywords() {
        assert_eq!(
            item(
                json!({"blobId":false,"mailboxIds":null,"keywords":null,"receivedAt":null}),
                &Map::new()
            )
            .err()
            .unwrap(),
            invalid(vec!["blobId", "mailboxIds", "keywords", "receivedAt"])
        );
        let folder = Uuid::new_v4();
        let mut value = valid(folder);
        value["untrusted field"] = json!(true);
        assert_eq!(item(value, &Map::new()).err().unwrap(), invalid(vec![]));
        let mut value = valid(folder);
        value["keywords"] = json!({"custom/a~b":true,"#folder":true});
        let parsed = item(value, &Map::new()).ok().unwrap();
        assert!(parsed.keywords.contains_key("#folder"));
    }
    #[test]
    fn creation_alias_collision_is_item_local_and_blob_tokens_stay_private() {
        let folder = Uuid::new_v4();
        let ids = Map::from_iter([("folder".into(), json!(folder))]);
        let mut good = valid(folder);
        good["mailboxIds"] = json!({"#folder":true});
        assert_eq!(item(good, &ids).ok().unwrap().folders, vec![folder]);
        let mut bad = valid(folder);
        bad["mailboxIds"] = json!({"#folder":true,folder.to_string():true});
        assert_eq!(item(bad, &ids).err().unwrap(), invalid(vec!["mailboxIds"]));
        let mut good = valid(folder);
        good["blobId"] = json!(format!("e_{}", Uuid::new_v4()));
        assert_eq!(item(good, &ids).err().unwrap(), invalid(vec!["blobId"]));
        assert!(item(valid(folder), &ids).is_ok());
    }
    #[test]
    fn explicit_dates_preserve_existing_lexer_and_inspect_every_original_fraction_digit() {
        for text in [
            "0000-01-01T00:00:00Z",
            "9999-12-31T23:59:59.999999Z",
            "2000-01-01t00:00:00z",
            "2000-1-1 0:0:0UTC",
            " 2000-01-01T00:00:00Z ",
            "1-01-01T00:00:00Z",
            "2000-01-01T00:00:00.123456000000000000+02:00",
            "2000-01-01T00:00:00.000000000000Z",
        ] {
            assert!(date(&json!(text)).is_some(), "valid legacy-compatible date");
        }
        for text in [
            "+002000-01-01T00:00:00Z",
            "+000000-01-01T00:00:00Z",
            "2016-12-31T23:59:60Z",
            "2000-01-01T00:00:00.1234560001Z",
            "2000-01-01T00:00:00.0000000001Z",
            "0000-01-01T00:00:00+00:01",
            "9999-12-31T23:59:59-00:01",
        ] {
            assert!(date(&json!(text)).is_none(), "invalid precision/year");
        }
    }
    #[test]
    fn budgeted_import_projection_matches_existing_outputs_and_received_uses_wire_order() {
        for raw in [
            b"Subject: Plain\r\n\r\nBody\r\n".as_slice(),
            b"Subject: =?utf-8?Q?caf=C3=A9?=\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG".as_slice(),
            b"Subject: Unknown CTE\r\nContent-Transfer-Encoding: x-unknown\r\n\r\nRaw".as_slice(),
            b"Content-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nText\r\n--x\r\nContent-Type: application/octet-stream\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC/w==\r\n--x--\r\n".as_slice(),
        ] {
            let old=Write::raw(raw).unwrap();let (new,_)=Write::import(raw,&mut crate::mime::WorkBudget::new()).unwrap();
            assert_eq!(old.parsed,new.parsed);assert_eq!(old.legacy,new.legacy);assert_eq!(old.seconds,new.seconds);assert_eq!(old.nanos,new.nanos);assert_eq!(old.format,new.format);
        }
        let raw=b"Received: malformed\r\nReceived: from mx (semi; (nested; note));\r\n Tue, 02 Jan 2024 03:04:05 +0200 (trailing; note)\r\nReceived: from later; Thu, 02 Jan 2025 03:04:05 +0200\r\n\r\nBody";
        let (_, received) = Write::import(raw, &mut crate::mime::WorkBudget::new()).unwrap();
        assert_eq!(
            received
                .unwrap()
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            "2024-01-02T01:04:05Z"
        );
    }
    #[test]
    fn import_work_and_clone_admission_are_cumulative_not_reset_per_item() {
        let raw = b"Subject: Budget\r\n\r\nBody";
        let (value, _) = Write::import(raw, &mut crate::mime::WorkBudget::new()).unwrap();
        let mut work = crate::mime::WorkBudget::new();
        work.charge(64 * 1024 * 1024 - 32768).unwrap();
        assert_eq!(
            value.import_clone(&mut work).err().unwrap().code,
            "tooLarge"
        );
        let mut work = crate::mime::WorkBudget::new();
        work.charge(64 * 1024 * 1024 - 10).unwrap();
        assert_eq!(
            Write::import(raw, &mut work).err().unwrap().code,
            "tooLarge"
        );
    }
}
