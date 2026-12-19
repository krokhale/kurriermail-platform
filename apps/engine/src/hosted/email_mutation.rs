//! The selected noncreate Email/set boundary; vendor drafts keep their own contract.
use super::{
    compose::Tx,
    creation_ids,
    error::{ApiError, ApiResult},
    get,
    mail::{current, decode_state, state},
    mutations::patch_component,
    store::{Actor, Kernel},
};
use serde_json::{Map, Value, json};
use sqlx::Acquire;
use std::collections::BTreeSet;
use uuid::Uuid;

pub(super) fn has_draft_create(args: &Value) -> bool {
    args.get("create")
        .and_then(Value::as_object)
        .is_some_and(|items| !items.is_empty())
}

struct Args {
    account: Uuid,
    guard: Option<String>,
    update: Map<String, Value>,
    destroy: Vec<String>,
}

fn target(value: &str) -> bool {
    creation_ids::valid_id(value) || value.strip_prefix('#').is_some_and(creation_ids::valid_id)
}

fn arguments(mut value: Value) -> ApiResult<Args> {
    let object = value.as_object_mut().ok_or_else(ApiError::invalid)?;
    if object.keys().any(|name| {
        !["accountId", "ifInState", "create", "update", "destroy"].contains(&name.as_str())
    }) {
        return Err(ApiError::invalid());
    }
    let account = object
        .get("accountId")
        .and_then(Value::as_str)
        .filter(|id| creation_ids::valid_id(id))
        .ok_or_else(ApiError::invalid)?;
    let guard = match object.get("ifInState") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.len() <= 2048 => Some(s.clone()),
        _ => return Err(ApiError::invalid()),
    };
    if object
        .get("create")
        .filter(|v| !v.is_null())
        .is_some_and(|v| v.as_object().is_none_or(|map| !map.is_empty()))
    {
        return Err(ApiError::invalid());
    }
    let updates = match object.get("update") {
        None | Some(Value::Null) => 0,
        Some(Value::Object(map)) if map.keys().all(|id| target(id)) => map.len(),
        _ => return Err(ApiError::invalid()),
    };
    let destroys = match object.get("destroy") {
        None | Some(Value::Null) => 0,
        Some(Value::Array(ids)) if ids.iter().all(|id| id.as_str().is_some_and(target)) => {
            ids.len()
        }
        _ => return Err(ApiError::invalid()),
    };
    // Fully typed syntax is checked before count; count precedes resolution/dedup.
    if updates + destroys > 100 {
        return Err(get::count_error());
    }
    let account = get::native(account).ok_or_else(ApiError::not_found)?;
    let update = match object.remove("update") {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    let destroy = match object.remove("destroy") {
        Some(Value::Array(ids)) => ids
            .into_iter()
            .map(|id| id.as_str().expect("validated string").to_owned())
            .collect(),
        _ => Vec::new(),
    };
    Ok(Args {
        account,
        guard,
        update,
        destroy,
    })
}

enum ItemError {
    NotFound,
    WillDestroy,
    InvalidPatch,
    Properties(Vec<&'static str>),
}
impl ItemError {
    fn value(self) -> Value {
        match self {
            Self::NotFound => json!({"type":"notFound"}),
            Self::WillDestroy => json!({"type":"willDestroy"}),
            Self::InvalidPatch => json!({"type":"invalidPatch"}),
            Self::Properties(roots) if !roots.is_empty() => {
                json!({"type":"invalidProperties","properties":roots})
            }
            Self::Properties(_) => json!({"type":"invalidProperties"}),
        }
    }
}

fn patch(
    mut value: Value,
    created: &Map<String, Value>,
) -> Result<(Value, Vec<&'static str>), ItemError> {
    let object = value.as_object_mut().ok_or(ItemError::InvalidPatch)?;
    let mut roots = BTreeSet::new();
    for name in ["keywords", "mailboxIds"] {
        if object.contains_key(name)
            && object
                .keys()
                .any(|key| key.starts_with(&format!("{name}/")))
        {
            return Err(ItemError::InvalidPatch);
        }
    }
    for name in object.keys() {
        if name == "keywords" || name == "mailboxIds" {
            roots.insert(if name == "keywords" {
                "keywords"
            } else {
                "mailboxIds"
            });
        } else if let Some(suffix) = name.strip_prefix("keywords/") {
            patch_component(suffix).map_err(|_| ItemError::InvalidPatch)?;
            roots.insert("keywords");
        } else if let Some(suffix) = name.strip_prefix("mailboxIds/") {
            patch_component(suffix).map_err(|_| ItemError::InvalidPatch)?;
            roots.insert("mailboxIds");
        } else {
            return Err(ItemError::Properties(Vec::new()));
        }
    }
    // Classify a whole-map reference collision before reusing the existing resolver.
    if let Some(Value::Object(folders)) = object.get("mailboxIds") {
        let mut seen = BTreeSet::new();
        if folders
            .keys()
            .any(|key| !seen.insert(creation_ids::resolve(key, created)))
        {
            return Err(ItemError::Properties(vec!["mailboxIds"]));
        }
    }
    if object.get("keywords").is_some_and(Value::is_null) {
        object.insert("keywords".into(), json!({}));
    }
    creation_ids::record(&mut value, created).map_err(|_| ItemError::InvalidPatch)?;
    Ok((value, roots.into_iter().collect()))
}

fn empty_map(value: Map<String, Value>) -> Value {
    if value.is_empty() {
        Value::Null
    } else {
        Value::Object(value)
    }
}

impl Kernel {
    pub async fn email_set(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        self.email_set_with_creations(actor, args, &Map::new())
            .await
    }

    pub(super) async fn email_set_with_creations(
        &self,
        actor: &Actor,
        args: Value,
        created: &Map<String, Value>,
    ) -> ApiResult<Value> {
        if has_draft_create(&args) {
            return self.draft_set(actor, args).await;
        }
        let args = arguments(args)?;
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account, true)
            .await?;
        let old = current(&mut tx, args.account, "Email").await?;
        if args
            .guard
            .as_ref()
            .is_some_and(|s| decode_state(s, args.account, "Email").ok() != Some(old))
        {
            return Err(ApiError {
                status: 409,
                code: "stateMismatch",
            });
        }
        let mut updates = Map::new();
        for (key, value) in args.update {
            if updates
                .insert(creation_ids::resolve(&key, created), value)
                .is_some()
            {
                return Err(ApiError::invalid());
            }
        }
        let mut seen = BTreeSet::new();
        let destroys = args
            .destroy
            .iter()
            .map(|key| creation_ids::resolve(key, created))
            .filter(|key| seen.insert(key.clone()))
            .collect::<Vec<_>>();
        let mut updated = Map::new();
        let mut not_updated = Map::new();
        for (key, value) in updates {
            if seen.contains(&key) {
                not_updated.insert(key, ItemError::WillDestroy.value());
                continue;
            }
            let mut item = tx.begin().await?;
            match self
                .update_email_item(&mut item, actor, args.account, &key, value, created)
                .await?
            {
                Ok(()) => {
                    item.commit().await?;
                    updated.insert(key, Value::Null);
                }
                Err(error) => {
                    item.rollback().await?;
                    not_updated.insert(key, error.value());
                }
            }
        }
        let mut destroyed = Vec::new();
        let mut not_destroyed = Map::new();
        for key in destroys {
            let mut item = tx.begin().await?;
            let result = match get::native(&key) {
                Some(id) => self.destroy_email(&mut item, actor, args.account, id).await,
                None => Err(ApiError::not_found()),
            };
            match result {
                Ok(()) => {
                    item.commit().await?;
                    destroyed.push(key);
                }
                Err(error) if error.code == "notFound" => {
                    item.rollback().await?;
                    not_destroyed.insert(key, ItemError::NotFound.value());
                }
                Err(_) => return Err(ApiError::unavailable()),
            }
        }
        let after = current(&mut tx, args.account, "Email").await?;
        tx.commit().await?;
        Ok(json!({
            "accountId":args.account,"oldState":state(args.account,"Email",old),
            "newState":state(args.account,"Email",after),"created":null,"notCreated":null,
            "updated":empty_map(updated),"notUpdated":empty_map(not_updated),
            "destroyed":if destroyed.is_empty(){Value::Null}else{json!(destroyed)},
            "notDestroyed":empty_map(not_destroyed)
        }))
    }

    async fn update_email_item(
        &self,
        tx: &mut Tx<'_>,
        actor: &Actor,
        account: Uuid,
        key: &str,
        value: Value,
        created: &Map<String, Value>,
    ) -> ApiResult<Result<(), ItemError>> {
        let Some(id) = get::native(key) else {
            return Ok(Err(ItemError::NotFound));
        };
        let present: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM engine_emails WHERE id=$1 AND account_id=$2 FOR UPDATE",
        )
        .bind(id)
        .bind(account)
        .fetch_optional(&mut **tx)
        .await?;
        if present.is_none() {
            return Ok(Err(ItemError::NotFound));
        }
        let (value, roots) = match patch(value, created) {
            Ok(value) => value,
            Err(error) => return Ok(Err(error)),
        };
        match self.patch_email(tx, actor, account, id, value).await {
            Ok(()) => Ok(Ok(())),
            Err(error) if error.code == "invalidRequest" => {
                // The shared validator does not identify which touched root failed.
                // Avoid falsely diagnosing another valid property in a mixed patch.
                Ok(Err(ItemError::Properties(if roots.len() == 1 {
                    roots
                } else {
                    Vec::new()
                })))
            }
            // The target is locked and live; this helper's other notFound is a folder.
            Err(error) if error.code == "notFound" => {
                Ok(Err(ItemError::Properties(vec!["mailboxIds"])))
            }
            Err(_) => Err(ApiError::unavailable()),
        }
    }
}
