use super::{
    compose::Tx,
    error::{ApiError, ApiResult},
    mail::{current, state},
    models,
    store::{Actor, Kernel},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::BTreeSet;
use uuid::Uuid;

// Conservative modern msg-id grammar for typed writes and grouping. Imported
// obsolete/invalid forms remain in raw MIME, but cannot inject keys or headers.
pub(super) fn valid_message_id(value: &str) -> bool {
    fn atom(value: &str) -> bool {
        !value.is_empty()
            && value.split('.').all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~".contains(&b))
            })
    }
    if value.len() > 998 || !value.is_ascii() {
        return false;
    }
    let Some((left, right)) = value.split_once('@') else {
        return false;
    };
    atom(left)
        && (atom(right)
            || right.starts_with('[')
                && right.ends_with(']')
                && right.len() > 2
                && right[1..right.len() - 1]
                    .bytes()
                    .all(|b| matches!(b, 33..=90 | 94..=126)))
}

pub(super) fn message_ids(header: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut comment = 0usize;
    let mut escaped = false;
    let mut start = None;
    for (i, b) in header.bytes().enumerate() {
        if comment > 0 {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'(' {
                comment += 1;
            } else if b == b')' {
                comment -= 1;
            }
            continue;
        }
        match b {
            b'(' if start.is_none() => comment = 1,
            b'<' => start = Some(i + 1),
            b'>' => {
                if let Some(begin) = start.take() {
                    let value = &header[begin..i];
                    if valid_message_id(value) && result.len() < 100 {
                        result.push(value.to_owned());
                    }
                }
            }
            _ => {}
        }
    }
    result
}

fn ids(parsed: &Value, field: &str) -> Vec<String> {
    parsed[field]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| valid_message_id(s))
        .take(100)
        .map(str::to_owned)
        .collect()
}

impl Kernel {
    pub(super) async fn prepare_reply(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Prepare {
            account_id: Uuid,
            email_id: Uuid,
            #[serde(default)]
            reply_all: bool,
        }
        let args: Prepare = models::input(&args)?;
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account_id, false)
            .await?;
        let parsed: Value =
            sqlx::query_scalar("SELECT parsed FROM engine_emails WHERE id=$1 AND account_id=$2")
                .bind(args.email_id)
                .bind(args.account_id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(ApiError::not_found)?;
        let aliases: Vec<String> =
            sqlx::query_scalar("SELECT email FROM engine_addresses WHERE account_id=$1 AND active")
                .bind(args.account_id)
                .fetch_all(&mut *tx)
                .await?;
        let mut seen = aliases
            .into_iter()
            .map(|s| s.to_ascii_lowercase())
            .collect::<BTreeSet<_>>();
        let addresses = |field: &str| parsed[field].as_array().cloned().unwrap_or_default();
        let mut to = Vec::new();
        let mut cc = Vec::new();
        let reply_to = addresses("replyTo");
        let primary = if reply_to.is_empty() {
            addresses("from")
        } else {
            reply_to
        };
        let mut push = |item: Value, target: &mut Vec<Value>| {
            let Some(address) = item["email"]
                .as_str()
                .and_then(|s| super::compose::email(s).ok())
            else {
                return;
            };
            if seen.insert(address.clone()) {
                let name = item["name"]
                    .as_str()
                    .filter(|s| s.len() <= 512 && !s.chars().any(char::is_control));
                target.push(json!({"email":address,"name":name}));
            }
        };
        for address in primary {
            push(address, &mut to);
        }
        if args.reply_all {
            for address in addresses("to") {
                push(address, &mut to);
            }
            for address in addresses("cc") {
                push(address, &mut cc);
            }
        }
        if to.len() + cc.len() > 50 {
            return Err(ApiError {
                status: 400,
                code: "tooManyRecipients",
            });
        }
        let parent = ids(&parsed, "messageId");
        let mut references = ids(&parsed, "references");
        if references.is_empty() {
            let prior = ids(&parsed, "inReplyTo");
            if prior.len() == 1 {
                references = prior;
            }
        }
        references.extend(parent.iter().cloned());
        if references.len() > 100 {
            return Err(ApiError::invalid());
        }
        let subject = parsed["subject"].as_str().unwrap_or_default();
        let subject = if subject
            .trim_start()
            .get(..3)
            .is_some_and(|s| s.eq_ignore_ascii_case("re:"))
        {
            subject.to_owned()
        } else {
            format!("Re: {subject}")
        };
        tx.commit().await?;
        Ok(
            json!({"accountId":args.account_id,"emailId":args.email_id,"to":to,"cc":cc,"subject":subject,"inReplyTo":parent,"references":references}),
        )
    }

    // Caller holds the tenant/account serialization lock. No independent lookup
    // outside this transaction may decide a published Email's immutable thread.
    pub(super) async fn assign_thread(
        &self,
        tx: &mut Tx<'_>,
        account: Uuid,
        parsed: &Value,
        preferred: Option<Uuid>,
    ) -> ApiResult<Uuid> {
        let keys = ["references", "inReplyTo", "messageId"]
            .into_iter()
            .flat_map(|field| ids(parsed, field))
            .map(|id| format!("{:x}", Sha256::digest(id.as_bytes())))
            .collect::<Vec<_>>();
        let subject: String = sqlx::query_scalar(
            "SELECT encode(sha256(convert_to(engine_thread_subject($1),'UTF8')),'hex')",
        )
        .bind(parsed["subject"].as_str().unwrap_or_default())
        .fetch_one(&mut **tx)
        .await?;
        let rows=sqlx::query("SELECT k.message_hash,k.thread_id FROM engine_thread_keys k WHERE k.account_id=$1 AND k.message_hash=ANY($2) AND k.subject_hash=$3 AND EXISTS(SELECT 1 FROM engine_emails e WHERE e.account_id=k.account_id AND e.thread_id=k.thread_id)")
            .bind(account).bind(&keys).bind(&subject).fetch_all(&mut **tx).await?;
        let thread = preferred
            .or_else(|| {
                keys.iter().find_map(|key| {
                    rows.iter()
                        .find(|r| r.get::<String, _>("message_hash") == *key)
                        .map(|r| r.get("thread_id"))
                })
            })
            .unwrap_or_else(Uuid::new_v4);
        for key in keys.into_iter().collect::<BTreeSet<_>>() {
            sqlx::query("INSERT INTO engine_thread_keys(account_id,subject_hash,message_hash,thread_id) VALUES($1,$4,$2,$3) ON CONFLICT(account_id,subject_hash,message_hash) DO UPDATE SET thread_id=excluded.thread_id WHERE NOT EXISTS(SELECT 1 FROM engine_emails e WHERE e.account_id=engine_thread_keys.account_id AND e.thread_id=engine_thread_keys.thread_id)")
                .bind(account).bind(key).bind(thread).bind(&subject).execute(&mut **tx).await?;
        }
        Ok(thread)
    }

    pub(super) async fn thread_get(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Get {
            account_id: Uuid,
            ids: Vec<Uuid>,
            properties: Option<Vec<String>>,
        }
        let args: Get = models::input(&args)?;
        if args.ids.len() > 100
            || args.properties.as_ref().is_some_and(|p| {
                p.len() > 2 || p.iter().any(|s| !matches!(s.as_str(), "id" | "emailIds"))
            })
        {
            return Err(ApiError::invalid());
        }
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account_id, false)
            .await?;
        let at = current(&mut tx, args.account_id, "Thread").await?;
        let rows=sqlx::query("SELECT thread_id,array_agg(id ORDER BY received_at,id) AS ids FROM engine_emails WHERE account_id=$1 AND thread_id=ANY($2) GROUP BY thread_id")
            .bind(args.account_id).bind(&args.ids).fetch_all(&mut *tx).await?;
        let mut list = Vec::new();
        let mut not_found = Vec::new();
        for id in args.ids.into_iter().collect::<BTreeSet<_>>() {
            if let Some(row) = rows.iter().find(|r| r.get::<Uuid, _>("thread_id") == id) {
                let mut item = json!({"id":id});
                if args
                    .properties
                    .as_ref()
                    .is_none_or(|p| p.iter().any(|s| s == "emailIds"))
                {
                    item["emailIds"] = json!(row.get::<Vec<Uuid>, _>("ids"));
                }
                list.push(item);
            } else {
                not_found.push(id);
            }
        }
        tx.commit().await?;
        Ok(
            json!({"accountId":args.account_id,"state":state(args.account_id,"Thread",at),"list":list,"notFound":not_found}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_ids_ignore_comments_and_invalid_tokens_without_case_folding() {
        assert_eq!(
            message_ids("(comment <fake@x>) <A@x>\r\n\t<b@x> (nested (x\\)y))"),
            vec!["A@x", "b@x"]
        );
        assert!(message_ids("<bad id@x> <a..b@x> bare@x <no-at> <x@a@b>").is_empty());
        assert!(valid_message_id("local@[127.0.0.1]"));
        assert!(!valid_message_id("a@x\r\nBcc:evil@x"));
    }
}
