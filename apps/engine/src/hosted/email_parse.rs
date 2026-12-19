//! Read-only interpretation. Origin authorization survives every derived boundary.
use super::{
    blob_route::{Origin, Route},
    error::{ApiError, ApiResult},
    mime_parts::{self, Fetch},
    store::{Actor, Kernel},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::Row;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use uuid::Uuid;

const DEFAULTS: &[&str] = &[
    "messageId",
    "inReplyTo",
    "references",
    "sender",
    "from",
    "to",
    "cc",
    "bcc",
    "replyTo",
    "subject",
    "sentAt",
    "hasAttachment",
    "preview",
    "bodyValues",
    "textBody",
    "htmlBody",
    "attachments",
];
const PROPERTIES: &[&str] = &[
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
];
fn defaults() -> Vec<String> {
    DEFAULTS.iter().map(|s| (*s).into()).collect()
}
fn body_defaults() -> Vec<String> {
    mime_parts::DEFAULT_FIELDS
        .iter()
        .map(|s| (*s).into())
        .collect()
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Args {
    account_id: Uuid,
    blob_ids: Vec<String>,
    #[serde(default = "defaults")]
    properties: Vec<String>,
    #[serde(default = "body_defaults")]
    body_properties: Vec<String>,
    #[serde(default)]
    fetch_text_body_values: bool,
    #[serde(default, rename = "fetchHTMLBodyValues")]
    fetch_html_body_values: bool,
    #[serde(default)]
    fetch_all_body_values: bool,
    #[serde(default)]
    max_body_value_bytes: u64,
}
#[derive(Clone, PartialEq, Eq)]
struct Reference {
    hash: String,
    size: i64,
    kind: String,
}
enum Outcome {
    Parsed(Value),
    NotParsable,
    NotFound,
}
fn too_large() -> ApiError {
    ApiError {
        status: 413,
        code: "tooLarge",
    }
}
fn add_bytes(total: &mut usize, bytes: usize) -> ApiResult<()> {
    *total = total
        .checked_add(bytes)
        .filter(|n| *n <= crate::blob::MAX_BLOB)
        .ok_or_else(too_large)?;
    Ok(())
}
async fn reference(
    tx: &mut super::compose::Tx<'_>,
    actor: &Actor,
    account: Uuid,
    origin: &Origin,
) -> ApiResult<Reference> {
    let row = match origin {
        Origin::Email(id) => sqlx::query("SELECT e.blob_hash,e.size,'message/rfc822'::text AS content_type FROM engine_emails e JOIN engine_accounts a ON a.id=e.account_id WHERE e.id=$1 AND e.account_id=$2 AND a.tenant_id=$3")
            .bind(id).bind(account).bind(actor.tenant).fetch_one(&mut **tx).await?,
        Origin::Upload(id) => sqlx::query("SELECT blob_hash,size,content_type FROM engine_uploads WHERE id=$1 AND account_id=$2 AND tenant_id=$3 AND principal_id=$4 AND expires_at>clock_timestamp()")
            .bind(id).bind(account).bind(actor.tenant).bind(actor.principal).fetch_one(&mut **tx).await?,
    };
    Ok(Reference {
        hash: row.get("blob_hash"),
        size: row.get("size"),
        kind: row.get("content_type"),
    })
}
fn resolve(
    raw: Arc<Vec<u8>>,
    route: &Route,
    kind: &str,
    work: &mut crate::mime::WorkBudget,
) -> ApiResult<(Arc<Vec<u8>>, String)> {
    let mut bytes = raw;
    let mut kind = kind.to_string();
    for path in &route.paths {
        let (next, next_kind) = mime_parts::extract_budgeted(&bytes, path, work)?;
        bytes = Arc::new(next);
        kind = next_kind;
    }
    Ok((bytes, kind))
}
fn interpretation(
    raw: &[u8],
    route: &Route,
    args: &Args,
    work: &mut crate::mime::WorkBudget,
) -> ApiResult<Value> {
    let mail = crate::mime::parse_budgeted(raw, work).map_err(mime_parts::parse_error)?;
    let has_body = args.properties.iter().any(|s| {
        [
            "bodyStructure",
            "textBody",
            "htmlBody",
            "attachments",
            "bodyValues",
        ]
        .contains(&s.as_str())
    });
    let body_fields = if has_body {
        args.body_properties.as_slice()
    } else {
        &[]
    };
    let view = mime_parts::inspect_projected(
        &mail,
        route,
        Fetch {
            text: args.fetch_text_body_values,
            html: args.fetch_html_body_values,
            all: args.fetch_all_body_values,
            max: args.max_body_value_bytes.min(65536) as usize,
        },
        Some(body_fields),
        work,
    )?;
    let mut object = Map::new();
    let conveniences = args
        .properties
        .iter()
        .any(|s| super::header_cache::FIELDS.contains(&s.as_str()));
    let headers = super::header_projection::requested(Some(&args.properties));
    if conveniences || headers {
        let block = super::header_projection::Block::parse(raw, work)?;
        if conveniences {
            object.extend(block.conveniences(work)?.fields);
        }
        if headers {
            block.append(&mut object, &args.properties, work)?;
        }
    }
    if args.properties.iter().any(|s| s == "preview") {
        object.insert(
            "preview".into(),
            json!(mime_parts::preview_budgeted(&mail, work)?),
        );
    }
    for field in ["id", "threadId", "mailboxIds", "keywords", "receivedAt"] {
        object.insert(field.into(), Value::Null);
    }
    object.insert("blobId".into(), json!(route.encode()));
    object.insert("size".into(), json!(raw.len()));
    object.insert("hasAttachment".into(), json!(!view.attachments.is_empty()));
    object.insert("bodyStructure".into(), view.structure);
    for (field, parts) in [
        ("textBody", view.text),
        ("htmlBody", view.html),
        ("attachments", view.attachments),
    ] {
        object.insert(field.into(), Value::Array(parts));
    }
    object.insert("bodyValues".into(), Value::Object(view.values));
    object.retain(|key, _| args.properties.contains(key));
    Ok(Value::Object(object))
}
type Input = (String, Route, Reference);
fn process(
    inputs: &[Input],
    cache: &BTreeMap<String, Arc<Vec<u8>>>,
    args: &Args,
) -> ApiResult<BTreeMap<String, Outcome>> {
    let mut outcomes = BTreeMap::new();
    let mut work = crate::mime::WorkBudget::new();
    let mut message_bytes = 0;
    for (id, route, source) in inputs {
        let result = resolve(cache[&source.hash].clone(), route, &source.kind, &mut work).and_then(
            |(bytes, _)| {
                add_bytes(&mut message_bytes, bytes.len())?;
                interpretation(&bytes, route, args, &mut work)
            },
        );
        let outcome = match result {
            Ok(value) => Outcome::Parsed(value),
            Err(error) if error.code == "notFound" => Outcome::NotFound,
            Err(error) if error.code == "invalidData" => Outcome::NotParsable,
            Err(error) => return Err(error),
        };
        outcomes.insert(id.clone(), outcome);
    }
    Ok(outcomes)
}
impl Kernel {
    pub async fn email_parse(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        let args: Args = serde_json::from_value(args).map_err(|_| ApiError::invalid())?;
        if args.blob_ids.len() > 100 || args.max_body_value_bytes > 9007199254740991 {
            return Err(ApiError::invalid());
        }
        super::header_projection::validate(&args.properties, PROPERTIES)?;
        mime_parts::validate_fields(Some(&args.body_properties))?;
        let account = args.account_id;
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, account, false).await?;
        let mut seen = BTreeSet::new();
        let ids = args
            .blob_ids
            .iter()
            .filter(|s| seen.insert((*s).clone()))
            .cloned()
            .collect::<Vec<_>>();
        let mut inputs = Vec::new();
        let mut sources = BTreeMap::new();
        for id in &ids {
            let Ok(route) = Route::parse(id) else {
                continue;
            };
            let source = match reference(&mut tx, actor, account, &route.origin).await {
                Ok(source) => source,
                Err(e) if e.code == "notFound" => continue,
                Err(e) => return Err(e),
            };
            sources.insert(route.origin.clone(), source.clone());
            inputs.push((id.clone(), route, source));
        }
        tx.commit().await?;
        if inputs.is_empty() {
            return Ok(
                json!({"accountId":account,"parsed":null,"notParsable":null,"notFound":if ids.is_empty(){Value::Null}else{json!(ids)}}),
            );
        }
        let mut hashes = BTreeMap::new();
        let mut source_bytes = 0;
        for source in sources.values() {
            if let Some(size) = hashes.insert(source.hash.clone(), source.size) {
                if size != source.size {
                    return Err(ApiError::unavailable());
                }
            } else {
                add_bytes(
                    &mut source_bytes,
                    usize::try_from(source.size).map_err(|_| ApiError::unavailable())?,
                )?;
            }
        }
        let lease = Arc::new(
            self.object_slots
                .clone()
                .acquire_owned()
                .await
                .map_err(|_| ApiError::unavailable())?,
        );
        let mut cache = BTreeMap::new();
        for (hash, size) in hashes {
            let bytes = self
                .blobs
                .load(&hash, lease.clone())
                .await
                .map_err(|_| ApiError::unavailable())?
                .ok_or_else(ApiError::unavailable)?;
            if bytes.len() as i64 != size {
                return Err(ApiError::unavailable());
            }
            cache.insert(hash, Arc::new(bytes));
        }
        let (mut outcomes, inputs) = tokio::task::spawn_blocking(move || {
            let _lease = lease;
            process(&inputs, &cache, &args).map(|values| (values, inputs))
        })
        .await
        .map_err(|_| ApiError::unavailable())??;
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, account, false).await?;
        for (id, route, original) in inputs {
            match reference(&mut tx, actor, account, &route.origin).await {
                Ok(current) if current == original => {}
                Ok(_) => {
                    outcomes.insert(id, Outcome::NotFound);
                }
                Err(e) if e.code == "notFound" => {
                    outcomes.insert(id, Outcome::NotFound);
                }
                Err(e) => return Err(e),
            }
        }
        tx.commit().await?;
        let mut parsed = Map::new();
        let mut not_parsable = Vec::new();
        let mut not_found = Vec::new();
        for id in ids {
            match outcomes.remove(&id).unwrap_or(Outcome::NotFound) {
                Outcome::Parsed(value) => {
                    parsed.insert(id, value);
                }
                Outcome::NotParsable => not_parsable.push(id),
                Outcome::NotFound => not_found.push(id),
            }
        }
        Ok(Value::Object(Map::from_iter([
            ("accountId".into(), json!(account)),
            (
                "parsed".into(),
                if parsed.is_empty() {
                    Value::Null
                } else {
                    Value::Object(parsed)
                },
            ),
            (
                "notParsable".into(),
                if not_parsable.is_empty() {
                    Value::Null
                } else {
                    json!(not_parsable)
                },
            ),
            (
                "notFound".into(),
                if not_found.is_empty() {
                    Value::Null
                } else {
                    json!(not_found)
                },
            ),
        ])))
    }
    pub(super) async fn download_derived(
        &self,
        actor: &Actor,
        account: Uuid,
        blob: &str,
    ) -> ApiResult<(Vec<u8>, String)> {
        let route = Route::parse(blob)?;
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, account, false).await?;
        let source = reference(&mut tx, actor, account, &route.origin).await?;
        tx.commit().await?;
        let lease = Arc::new(
            self.object_slots
                .clone()
                .acquire_owned()
                .await
                .map_err(|_| ApiError::unavailable())?,
        );
        let bytes = self
            .blobs
            .load(&source.hash, lease.clone())
            .await
            .map_err(|_| ApiError::unavailable())?
            .ok_or_else(ApiError::unavailable)?;
        if bytes.len() as i64 != source.size {
            return Err(ApiError::unavailable());
        }
        let kind = source.kind.clone();
        let copied = route.clone();
        let (bytes, kind) = tokio::task::spawn_blocking(move || {
            let _lease = lease;
            resolve(
                Arc::new(bytes),
                &copied,
                &kind,
                &mut crate::mime::WorkBudget::new(),
            )
            .map(|(bytes, kind)| ((*bytes).clone(), kind))
        })
        .await
        .map_err(|_| ApiError::unavailable())??;
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, account, false).await?;
        if reference(&mut tx, actor, account, &route.origin).await? != source {
            return Err(ApiError::not_found());
        }
        tx.commit().await?;
        Ok((bytes, kind))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(properties: Value) -> Args {
        serde_json::from_value(json!({"accountId":Uuid::new_v4(),"blobIds":[],"properties":properties,"bodyProperties":["partId","blobId","subParts"],"fetchAllBodyValues":true})).unwrap()
    }
    #[test]
    fn interpretation_projects_null_metadata_and_keeps_decoded_line_endings() {
        let route = Route::parse(&format!("u_{}", Uuid::new_v4())).unwrap();
        let raw = "Subject: café\r\nContent-Type: text/plain; charset=utf-8\r\n\r\ncafé\r\nline"
            .as_bytes();
        let args = args(json!([
            "id",
            "threadId",
            "mailboxIds",
            "keywords",
            "receivedAt",
            "subject",
            "size",
            "bodyValues",
            "bodyStructure"
        ]));
        let mut budget = crate::mime::WorkBudget::new();
        let value = interpretation(raw, &route, &args, &mut budget).unwrap();
        for field in ["id", "threadId", "mailboxIds", "keywords", "receivedAt"] {
            assert!(value[field].is_null());
        }
        assert_eq!(value["subject"], "café");
        assert_eq!(value["bodyValues"]["1"]["value"], "café\nline");
        let derived = Route::parse(value["bodyStructure"]["blobId"].as_str().unwrap()).unwrap();
        assert_eq!(
            &*resolve(
                Arc::new(raw.to_vec()),
                &derived,
                "message/rfc822",
                &mut budget
            )
            .unwrap()
            .0,
            "café\r\nline".as_bytes()
        );
        assert_eq!(
            interpretation(raw, &route, &super::tests::args(json!([])), &mut budget).unwrap(),
            json!({})
        );
    }
    #[test]
    fn strict_transfer_failure_is_not_empty_and_work_limit_is_method_failure() {
        let route = Route::parse(&format!("u_{}", Uuid::new_v4())).unwrap();
        let raw = b"Content-Type: application/octet-stream\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG";
        assert!(
            interpretation(
                raw,
                &route,
                &args(json!([])),
                &mut crate::mime::WorkBudget::new()
            )
            .is_err_and(|e| e.code == "invalidData")
        );
        let mut exhausted = crate::mime::WorkBudget::new();
        exhausted.charge(64 * 1024 * 1024).unwrap();
        assert!(
            interpretation(b"\r\n", &route, &args(json!([])), &mut exhausted)
                .is_err_and(|e| e.code == "tooLarge")
        );
        let mut limited = args(json!(["bodyValues"]));
        limited.max_body_value_bytes = 1;
        let value = interpretation(
            "Content-Type: text/plain; charset=utf-8\r\n\r\né".as_bytes(),
            &route,
            &limited,
            &mut crate::mime::WorkBudget::new(),
        )
        .unwrap();
        assert_eq!(value["bodyValues"]["1"]["value"], "");
        assert_eq!(value["bodyValues"]["1"]["isTruncated"], true);
    }
    #[test]
    fn explicit_message_boundary_preflights_decoded_headers_not_base64_as_headers() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let source = Route::parse(&format!("u_{}", Uuid::new_v4())).unwrap();
        let inner = [
            b"Subject: Large valid inner\r\n\r\n".as_slice(),
            vec![b'x'; 100000].as_slice(),
        ]
        .concat();
        let raw = format!(
            "Content-Type: message/rfc822\r\nContent-Transfer-Encoding: base64\r\n\r\n{}",
            STANDARD.encode(&inner)
        )
        .into_bytes();
        // The published legacy resolver is unchanged; the explicit parse path
        // preflights attached messages only after an actual decoded boundary.
        assert!(crate::mime::parse(&raw).is_err());
        let derived = source.descendant("1").unwrap();
        let route = Route::parse(&derived).unwrap();
        let mut work = crate::mime::WorkBudget::new();
        let (decoded, _) = resolve(Arc::new(raw), &route, "message/rfc822", &mut work).unwrap();
        assert_eq!(*decoded, inner);
        assert_eq!(
            interpretation(&decoded, &route, &args(json!(["subject"])), &mut work).unwrap()["subject"],
            "Large valid inner"
        );
    }
}
