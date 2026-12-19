//! Current-grant, bounded changes over the existing atomic journal checkpoints.
use super::{
    error::{ApiError, ApiResult},
    get,
    mail::{current, decode_state, state},
    store::{Actor, Kernel},
};
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const MAX_IDS: usize = 1000;
const MAX_ROWS: usize = 10000;
fn resync() -> ApiError {
    ApiError {
        status: 400,
        code: "cannotCalculateChanges",
    }
}
struct Read {
    account: Uuid,
    since: String,
    limit: usize,
}
fn arguments(value: Value) -> ApiResult<Read> {
    let object = value.as_object().ok_or_else(ApiError::invalid)?;
    if object
        .keys()
        .any(|k| !["accountId", "sinceState", "maxChanges"].contains(&k.as_str()))
    {
        return Err(ApiError::invalid());
    }
    let account = value["accountId"]
        .as_str()
        .filter(|s| super::creation_ids::valid_id(s))
        .ok_or_else(ApiError::invalid)?;
    let since = value["sinceState"]
        .as_str()
        .filter(|s| s.len() <= 2048)
        .ok_or_else(ApiError::invalid)?;
    let limit = match object.get("maxChanges").filter(|v| !v.is_null()) {
        None => MAX_IDS,
        Some(value) => {
            let limit = get::integer(value, false)?;
            if limit == 0 {
                return Err(ApiError::invalid());
            }
            limit.min(MAX_IDS as i64) as usize
        }
    };
    Ok(Read {
        account: get::native(account).ok_or_else(ApiError::not_found)?,
        since: since.to_owned(),
        limit,
    })
}
// Selected reader only. Write guards and stored replay results keep their codec.
fn cursor(value: &str, account: Uuid, kind: &str) -> ApiResult<i64> {
    let checkpoint = decode_state(value, account, kind)?;
    if state(account, kind, checkpoint) != value {
        return Err(resync());
    }
    Ok(checkpoint)
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Created,
    Updated,
    Destroyed,
}
impl Change {
    fn read(value: &str) -> ApiResult<Self> {
        match value {
            "created" => Ok(Self::Created),
            "updated" => Ok(Self::Updated),
            "destroyed" => Ok(Self::Destroyed),
            _ => Err(ApiError::unavailable()),
        }
    }
}
struct Entry {
    checkpoint: i64,
    id: Uuid,
    change: Change,
}
struct Page {
    boundary: i64,
    created: Vec<Uuid>,
    updated: Vec<Uuid>,
    destroyed: Vec<Uuid>,
}
fn page(since: i64, at: i64, limit: usize, entries: Vec<Entry>) -> ApiResult<Page> {
    if entries.len() > MAX_ROWS {
        return Err(resync());
    }
    let mut grouped = BTreeMap::<i64, Vec<(Uuid, Change)>>::new();
    for entry in entries {
        grouped
            .entry(entry.checkpoint)
            .or_default()
            .push((entry.id, entry.change));
    }
    let mut objects = BTreeMap::<Uuid, (Change, Change)>::new();
    let mut boundary = since;
    for (checkpoint, items) in grouped {
        // Only new IDs need a temporary set; never clone all prior touched IDs.
        let mut new = BTreeSet::new();
        for (id, _) in &items {
            if !objects.contains_key(id) {
                new.insert(*id);
            }
            if new.len() + objects.len() > limit {
                break;
            }
        }
        if new.len() + objects.len() > limit {
            if boundary == since {
                return Err(resync());
            }
            break;
        }
        for (id, change) in items {
            objects
                .entry(id)
                .and_modify(|(_, last)| *last = change)
                .or_insert((change, change));
        }
        boundary = checkpoint;
    }
    if objects.is_empty() {
        boundary = at;
    }
    let mut result = Page {
        boundary,
        created: Vec::new(),
        updated: Vec::new(),
        destroyed: Vec::new(),
    };
    for (id, (first, last)) in objects {
        if first == Change::Created {
            if last != Change::Destroyed {
                result.created.push(id);
            }
        } else if last == Change::Destroyed {
            result.destroyed.push(id);
        } else {
            result.updated.push(id);
        }
    }
    Ok(result)
}
impl Kernel {
    pub async fn mail_changes(&self, actor: &Actor, kind: &str, args: Value) -> ApiResult<Value> {
        if !matches!(kind, "Email" | "Mailbox" | "Thread") {
            return Err(ApiError::invalid());
        }
        let args = arguments(args)?;
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account, false)
            .await?;
        // Semantic cursor errors must not precede current account authorization.
        let since = cursor(&args.since, args.account, kind)?;
        let at = current(&mut tx, args.account, kind).await?;
        if since > at {
            return Err(resync());
        }
        if since > 0 {
            let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM engine_changes WHERE account_id=$1 AND object_type=$2 AND state=$3)").bind(args.account).bind(kind).bind(since).fetch_one(&mut *tx).await?;
            if !exists {
                return Err(resync());
            }
        }
        let rows=sqlx::query("SELECT state,object_id,change_kind FROM engine_changes WHERE account_id=$1 AND object_type=$2 AND state>$3 AND state<=$4 ORDER BY state,object_id LIMIT 10001").bind(args.account).bind(kind).bind(since).bind(at).fetch_all(&mut *tx).await?;
        if rows.len() > MAX_ROWS {
            return Err(resync());
        }
        let entries = rows
            .iter()
            .map(|r| {
                Ok(Entry {
                    checkpoint: r.get("state"),
                    id: r.get("object_id"),
                    change: Change::read(r.get("change_kind"))?,
                })
            })
            .collect::<ApiResult<Vec<_>>>()?;
        let page = page(since, at, args.limit, entries)?;
        tx.commit().await?;
        let mut result = json!({"accountId":args.account,"oldState":args.since,"newState":state(args.account,kind,page.boundary),"hasMoreChanges":page.boundary<at,"created":page.created,"updated":page.updated,"destroyed":page.destroyed});
        if kind == "Mailbox" {
            result["updatedProperties"] = Value::Null;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(checkpoint: i64, id: u128, change: Change) -> Entry {
        Entry {
            checkpoint,
            id: Uuid::from_u128(id),
            change,
        }
    }
    #[test]
    fn complete_checkpoints_and_cancelled_empty_continuation_preserve_progress() {
        let p = page(
            0,
            3,
            1,
            vec![
                entry(1, 1, Change::Created),
                entry(2, 1, Change::Destroyed),
                entry(3, 2, Change::Created),
            ],
        )
        .unwrap();
        assert_eq!(p.boundary, 2);
        assert!(p.created.is_empty() && p.updated.is_empty() && p.destroyed.is_empty());
        let p = page(2, 3, 1, vec![entry(3, 2, Change::Created)]).unwrap();
        assert_eq!(p.boundary, 3);
        assert_eq!(p.created, vec![Uuid::from_u128(2)]);
        assert!(
            page(
                0,
                1,
                1,
                vec![entry(1, 1, Change::Updated), entry(1, 2, Change::Updated)]
            )
            .is_err()
        );
        let p = page(4, 4, 1, vec![]).unwrap();
        assert_eq!(p.boundary, 4);
    }
    #[test]
    fn native_lifecycle_coalescing_is_sorted_unique_and_keeps_first_kind() {
        let p = page(
            0,
            3,
            10,
            vec![
                entry(1, 4, Change::Created),
                entry(2, 4, Change::Updated),
                entry(1, 3, Change::Updated),
                entry(2, 3, Change::Destroyed),
                entry(1, 2, Change::Created),
                entry(2, 2, Change::Destroyed),
                entry(1, 1, Change::Updated),
                entry(3, 1, Change::Updated),
            ],
        )
        .unwrap();
        assert_eq!(p.created, vec![Uuid::from_u128(4)]);
        assert_eq!(p.updated, vec![Uuid::from_u128(1)]);
        assert_eq!(p.destroyed, vec![Uuid::from_u128(3)]);
        assert_eq!(p.boundary, 3);
        let rows = (1..=10000).map(|n| entry(n, 1, Change::Updated)).collect();
        assert_eq!(page(0, 10000, 1, rows).unwrap().boundary, 10000);
        assert!(
            page(
                0,
                10001,
                1,
                (1..=10001).map(|n| entry(n, 1, Change::Updated)).collect()
            )
            .is_err()
        );
    }
    #[test]
    fn positive_represented_limits_defaults_strict_keys_and_native_accounts() {
        let account = Uuid::new_v4();
        for (literal, limit) in [
            ("null", 1000),
            ("1", 1),
            ("1.0", 1),
            ("1e0", 1),
            ("1001", 1000),
            ("9007199254740991", 1000),
        ] {
            let value: Value = serde_json::from_str(literal).unwrap();
            assert_eq!(
                arguments(json!({"accountId":account,"sinceState":"","maxChanges":value}))
                    .unwrap()
                    .limit,
                limit
            );
        }
        assert_eq!(
            arguments(json!({"accountId":account,"sinceState":""}))
                .unwrap()
                .limit,
            1000
        );
        for literal in [
            "0",
            "-0.0",
            "-1",
            "1.5",
            "9007199254740992",
            "true",
            "\"1\"",
        ] {
            let value: Value = serde_json::from_str(literal).unwrap();
            assert!(
                arguments(json!({"accountId":account,"sinceState":"","maxChanges":value})).is_err()
            );
        }
        for value in [
            json!({"accountId":account,"sinceState":null}),
            json!({"accountId":account}),
            json!({"accountId":account,"sinceState":"x","extra":null}),
            json!({"accountId":account,"sinceState":"é".repeat(1025)}),
        ] {
            assert!(arguments(value).is_err());
        }
        assert_eq!(
            arguments(json!({"accountId":account.to_string().replace('-',""),"sinceState":"x"}))
                .err()
                .unwrap()
                .code,
            "notFound"
        );
    }
    #[test]
    fn only_reader_canonicalizes_cursor_and_shared_write_decoder_is_unchanged() {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        let account = Uuid::new_v4();
        for kind in ["Email", "Mailbox", "Thread"] {
            for n in [0, 1, 10000, i64::MAX] {
                assert_eq!(cursor(&state(account, kind, n), account, kind).unwrap(), n);
            }
            for number in ["+1", "01", "-0"] {
                let alias = URL_SAFE_NO_PAD.encode(format!("v1:{account}:{kind}:{number}"));
                assert!(decode_state(&alias, account, kind).is_ok());
                assert_eq!(
                    cursor(&alias, account, kind).unwrap_err().code,
                    "cannotCalculateChanges"
                );
            }
            for token in [
                "".to_owned(),
                "invalid".to_owned(),
                state(Uuid::new_v4(), kind, 0),
                state(account, "query-v3-Email", 1),
            ] {
                assert!(cursor(&token, account, kind).is_err());
            }
        }
    }
}
