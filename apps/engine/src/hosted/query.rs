//! Bounded query predicates; only fixed SQL fragments and owned bound values.
use super::{
    error::{ApiError, ApiResult},
    mail::{current, state},
    store::{Actor, Kernel},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, QueryBuilder, Row};
use std::collections::BTreeSet;
use uuid::Uuid;

fn unsupported_filter() -> ApiError {
    ApiError {
        status: 400,
        code: "unsupportedFilter",
    }
}
fn unsupported_sort() -> ApiError {
    ApiError {
        status: 400,
        code: "unsupportedSort",
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Query {
    account_id: Uuid,
    filter: Option<Value>,
    sort: Option<Vec<Comparator>>,
    position: Option<i64>,
    anchor: Option<String>,
    anchor_offset: Option<i64>,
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
    keyword: Option<String>,
    collation: Option<String>,
}
fn yes() -> bool {
    true
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Condition {
    in_mailbox: Option<Uuid>,
    in_mailbox_other_than: Option<Vec<Uuid>>,
    before: Option<chrono::DateTime<chrono::Utc>>,
    after: Option<chrono::DateTime<chrono::Utc>>,
    min_size: Option<u64>,
    max_size: Option<u64>,
    has_attachment: Option<bool>,
    has_keyword: Option<String>,
    not_keyword: Option<String>,
    all_in_thread_have_keyword: Option<String>,
    some_in_thread_have_keyword: Option<String>,
    none_in_thread_have_keyword: Option<String>,
    subject: Option<String>,
    from: Option<String>,
    to: Option<String>,
    cc: Option<String>,
    bcc: Option<String>,
}
fn text(value: String) -> ApiResult<String> {
    if value.len() > 1024 || value.contains('\0') {
        Err(ApiError::invalid())
    } else {
        Ok(value)
    }
}
fn thread_keyword(q: &mut QueryBuilder<Postgres>, keyword: String, all: bool) {
    q.push(if all { "NOT EXISTS(" } else { "EXISTS(" });
    q.push("SELECT 1 FROM engine_emails t WHERE t.account_id=e.account_id AND t.thread_id=e.thread_id AND ");
    if all {
        q.push("NOT(");
    }
    q.push("t.keywords ? ").push_bind(keyword);
    if all {
        q.push(")");
    }
    q.push(")");
}
fn predicate(
    q: &mut QueryBuilder<Postgres>,
    value: Value,
    depth: usize,
    budget: &mut usize,
) -> ApiResult<()> {
    if depth > 8 || *budget == 0 {
        return Err(ApiError::invalid());
    }
    *budget -= 1;
    let object = value.as_object().ok_or_else(ApiError::invalid)?;
    if let Some(operator) = object.get("operator") {
        let operator = operator
            .as_str()
            .filter(|s| matches!(*s, "AND" | "OR" | "NOT"))
            .ok_or_else(ApiError::invalid)?;
        let children = object
            .get("conditions")
            .and_then(Value::as_array)
            .ok_or_else(ApiError::invalid)?;
        if object.len() != 2 {
            return Err(ApiError::invalid());
        }
        if children.is_empty() {
            q.push(if operator == "OR" { "FALSE" } else { "TRUE" });
            return Ok(());
        }
        q.push(if operator == "NOT" { "NOT(" } else { "(" });
        for (i, child) in children.iter().enumerate() {
            if i > 0 {
                q.push(if operator == "AND" { " AND " } else { " OR " });
            }
            predicate(q, child.clone(), depth + 1, budget)?;
        }
        q.push(")");
        return Ok(());
    }
    const FIELDS: &[&str] = &[
        "inMailbox",
        "inMailboxOtherThan",
        "before",
        "after",
        "minSize",
        "maxSize",
        "hasAttachment",
        "hasKeyword",
        "notKeyword",
        "allInThreadHaveKeyword",
        "someInThreadHaveKeyword",
        "noneInThreadHaveKeyword",
        "subject",
        "from",
        "to",
        "cc",
        "bcc",
    ];
    if object.keys().any(|s| !FIELDS.contains(&s.as_str())) {
        return Err(unsupported_filter());
    }
    if object.len() > *budget || object.values().any(Value::is_null) {
        return Err(ApiError::invalid());
    }
    *budget -= object.len();
    let c: Condition = serde_json::from_value(value).map_err(|_| ApiError::invalid())?;
    q.push("(TRUE");
    if let Some(folder) = c.in_mailbox {
        q.push(
            " AND EXISTS(SELECT 1 FROM engine_memberships m WHERE m.email_id=e.id AND m.folder_id=",
        )
        .push_bind(folder)
        .push(")");
    }
    if let Some(folders) = c.in_mailbox_other_than {
        if folders.len() > 100 {
            return Err(ApiError::invalid());
        }
        q.push(" AND EXISTS(SELECT 1 FROM engine_memberships m WHERE m.email_id=e.id AND NOT(m.folder_id=ANY(").push_bind(folders).push(")))");
    }
    for (date, operator) in [(c.before, "<"), (c.after, ">=")] {
        if let Some(date) = date {
            q.push(" AND e.received_at ").push(operator).push_bind(date);
        }
    }
    for (size, operator) in [(c.min_size, ">="), (c.max_size, "<")] {
        if let Some(size) = size {
            q.push(" AND e.size ")
                .push(operator)
                .push_bind(i64::try_from(size).map_err(|_| ApiError::invalid())?);
        }
    }
    for (keyword, negate) in [(c.has_keyword, false), (c.not_keyword, true)] {
        if let Some(keyword) = keyword {
            q.push(if negate {
                " AND NOT(e.keywords ? "
            } else {
                " AND (e.keywords ? "
            })
            .push_bind(text(keyword)?)
            .push(")");
        }
    }
    for (keyword, all, negate) in [
        (c.all_in_thread_have_keyword, true, false),
        (c.some_in_thread_have_keyword, false, false),
        (c.none_in_thread_have_keyword, false, true),
    ] {
        if let Some(keyword) = keyword {
            q.push(" AND ");
            if negate {
                q.push("NOT(");
            }
            thread_keyword(q, text(keyword)?, all);
            if negate {
                q.push(")");
            }
        }
    }
    if let Some(has) = c.has_attachment {
        q.push(" AND coalesce(e.parsed->'hasAttachment'='true'::jsonb,false)=")
            .push_bind(has);
    }
    if let Some(subject) = c.subject {
        q.push(" AND strpos(lower(coalesce(e.parsed->>'subject','')),lower(")
            .push_bind(text(subject)?)
            .push("))>0");
    }
    for (field, needle) in [("from", c.from), ("to", c.to), ("cc", c.cc), ("bcc", c.bcc)] {
        if let Some(needle) = needle {
            q.push(" AND EXISTS(SELECT 1 FROM jsonb_array_elements(CASE WHEN jsonb_typeof(e.parsed->'").push(field).push("')='array' THEN e.parsed->'").push(field).push("' ELSE '[]'::jsonb END) a WHERE strpos(lower(coalesce(a->>'name','') || ' ' || coalesce(a->>'email','')),lower(").push_bind(text(needle)?).push("))>0)");
        }
    }
    q.push(")");
    Ok(())
}

impl Kernel {
    pub async fn mail_query(&self, actor: &Actor, kind: &str, args: Value) -> ApiResult<Value> {
        if kind == "Mailbox" {
            return self.mailbox_query(actor, args).await;
        }
        let unlimited = args.get("limit").is_some_and(Value::is_null);
        let args: Query = serde_json::from_value(args).map_err(|_| ApiError::invalid())?;
        if kind != "Email" && args.collapse_threads == Some(true) {
            return Err(ApiError::invalid());
        }
        let sorts = args.sort.unwrap_or_else(|| {
            vec![Comparator {
                property: if kind == "Email" {
                    "receivedAt"
                } else {
                    "name"
                }
                .into(),
                is_ascending: kind != "Email",
                keyword: None,
                collation: None,
            }]
        });
        if sorts.len() > 4
            || args
                .anchor
                .as_ref()
                .is_some_and(|s| !super::creation_ids::valid_id(s))
        {
            return Err(ApiError::invalid());
        }
        if kind == "Mailbox"
            && (sorts.len() > 1
                || sorts.iter().any(|s| {
                    s.property != "name"
                        || s.collation
                            .as_ref()
                            .is_some_and(|c| c != "i;unicode-casemap")
                }))
        {
            return Err(unsupported_sort());
        }
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account_id, false)
            .await?;
        let at = current(&mut tx, args.account_id, kind).await?;
        let mut q = QueryBuilder::<Postgres>::new(if kind == "Email" {
            "SELECT e.id,e.thread_id FROM engine_emails e WHERE e.account_id="
        } else {
            "SELECT e.id,e.name FROM engine_folders e WHERE e.account_id="
        });
        q.push_bind(args.account_id);
        if kind == "Email" {
            q.push(" AND ");
            predicate(&mut q, args.filter.unwrap_or(json!({})), 1, &mut 64)?;
        } else if args.filter.is_some_and(|v| v != json!({})) {
            return Err(unsupported_filter());
        }
        if kind == "Email" {
            q.push(" ORDER BY ");
            for (i, sort) in sorts.iter().enumerate() {
                if i > 0 {
                    q.push(",");
                }
                match sort.property.as_str() {
                    "receivedAt" => {
                        q.push("e.received_at");
                    }
                    "size" => {
                        q.push("e.size");
                    }
                    "sentAt" => {
                        q.push("(CASE WHEN e.header_cache_format=2 THEN e.sent_at_sort_seconds ELSE engine_legacy_sent_at_seconds_v1(e.parsed->'sentAt') END)");
                        q.push(if sort.is_ascending {
                            " ASC NULLS FIRST,"
                        } else {
                            " DESC NULLS LAST,"
                        });
                        q.push("(CASE WHEN e.header_cache_format=2 THEN e.sent_at_sort_nanos ELSE CASE WHEN engine_legacy_sent_at_seconds_v1(e.parsed->'sentAt') IS NOT NULL THEN 0 END END)");
                    }
                    "hasKeyword" => {
                        q.push("(e.keywords ? ")
                            .push_bind(text(sort.keyword.clone().ok_or_else(ApiError::invalid)?)?)
                            .push(")");
                    }
                    "allInThreadHaveKeyword" | "someInThreadHaveKeyword" => thread_keyword(
                        &mut q,
                        text(sort.keyword.clone().ok_or_else(ApiError::invalid)?)?,
                        sort.property == "allInThreadHaveKeyword",
                    ),
                    _ => return Err(unsupported_sort()),
                }
                q.push(if sort.is_ascending {
                    " ASC NULLS FIRST"
                } else {
                    " DESC NULLS LAST"
                });
            }
            if !sorts.is_empty() {
                q.push(",");
            }
            q.push("e.id ASC");
        } else {
            q.push(" ORDER BY e.id");
        }
        q.push(" LIMIT 10001");
        let mut rows = q.build().fetch_all(&mut *tx).await?;
        if rows.len() > 10000 {
            return Err(unsupported_filter());
        }
        if kind == "Mailbox" {
            let mut names = std::collections::BTreeMap::new();
            for row in &rows {
                names.insert(
                    row.get::<Uuid, _>("id"),
                    crate::dav_query::fold(&row.get::<String, _>("name"), "i;unicode-casemap"),
                );
            }
            rows.sort_by(|a, b| {
                let aid = a.get::<Uuid, _>("id");
                let bid = b.get::<Uuid, _>("id");
                let order = names[&aid].cmp(&names[&bid]);
                let order = if sorts.first().is_none_or(|s| s.is_ascending) {
                    order
                } else {
                    order.reverse()
                };
                order.then(aid.cmp(&bid))
            });
        }
        let mut seen = BTreeSet::new();
        let rows = rows
            .into_iter()
            .filter(|r| {
                args.collapse_threads != Some(true) || seen.insert(r.get::<Uuid, _>("thread_id"))
            })
            .collect::<Vec<_>>();
        let total = rows.len();
        let position = if let Some(anchor) = args.anchor {
            let index = rows
                .iter()
                .position(|r| r.get::<Uuid, _>("id").to_string() == anchor)
                .ok_or(ApiError {
                    status: 400,
                    code: "anchorNotFound",
                })?;
            (index as i64)
                .saturating_add(args.anchor_offset.unwrap_or(0))
                .max(0) as u64
        } else {
            let position = args.position.unwrap_or(0);
            if position < 0 {
                (total as i64).saturating_add(position).max(0) as u64
            } else {
                position as u64
            }
        };
        let limit = args
            .limit
            .unwrap_or(if unlimited { 1000 } else { 50 })
            .min(1000);
        let ids = rows
            .into_iter()
            .skip(position as usize)
            .take(limit as usize)
            .map(|r| r.get::<Uuid, _>("id"))
            .collect::<Vec<_>>();
        tx.commit().await?;
        let query_kind = if kind == "Email" {
            "query-v3-Email"
        } else {
            "query-v2-Mailbox"
        };
        let mut result = json!({"accountId":args.account_id,"queryState":state(args.account_id,query_kind,at),"canCalculateChanges":false,"position":position,"ids":ids,"limit":limit});
        if args.calculate_total == Some(true) {
            result["total"] = json!(total);
        }
        Ok(result)
    }

    pub(super) async fn query_changes(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        let account = args["accountId"]
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or_else(ApiError::invalid)?;
        let since = args["sinceQueryState"]
            .as_str()
            .filter(|s| s.len() <= 2048)
            .ok_or_else(ApiError::invalid)?;
        let _ = since;
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, account, false).await?;
        tx.commit().await?;
        Err(ApiError {
            status: 400,
            code: "cannotCalculateChanges",
        })
    }
}
