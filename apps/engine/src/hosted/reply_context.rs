//! Explicit local parent preference; never an authorization or remote alias.
use super::{
    compose::Tx,
    error::{ApiError, ApiResult},
    store::Kernel,
};
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};
use std::collections::BTreeMap;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

pub(super) fn invalid() -> ApiError {
    ApiError {
        status: 400,
        code: "invalidReplyContext",
    }
}
pub(super) async fn subject_key(tx: &mut Tx<'_>, subject: &str) -> ApiResult<String> {
    let subject = subject.nfc().collect::<String>();
    Ok(sqlx::query_scalar(
        "SELECT encode(sha256(convert_to(engine_thread_subject($1),'UTF8')),'hex')",
    )
    .bind(subject)
    .fetch_one(&mut **tx)
    .await?)
}
pub(super) fn ancestry(parsed: &Value) -> ApiResult<(Vec<String>, Vec<String>)> {
    let parent = super::threads::ids(parsed, "messageId");
    let mut references = super::threads::ids(parsed, "references");
    if references.is_empty() {
        let prior = super::threads::ids(parsed, "inReplyTo");
        if prior.len() == 1 {
            references = prior;
        }
    }
    references.extend(parent.iter().cloned());
    if references.len() > 100 {
        return Err(ApiError::invalid());
    }
    Ok((parent, references))
}
#[derive(Clone)]
pub(super) struct Plan {
    pub context: Option<Value>,
    pub preferred: Option<Uuid>,
    pub explicit: bool,
    pub parent: Option<(Uuid, String, i64, Uuid)>,
}
pub(super) struct Input<'a> {
    pub supplied: Option<&'a Value>,
    pub prior: Option<&'a PgRow>,
    pub subject: &'a str,
    pub in_reply_to: &'a [String],
    pub references: &'a [String],
    pub ordinary: Option<Uuid>,
}
impl Kernel {
    pub(super) async fn draft_reply_plan(
        &self,
        tx: &mut Tx<'_>,
        account: Uuid,
        input: Input<'_>,
    ) -> ApiResult<Plan> {
        let Input {
            supplied: input,
            prior,
            subject,
            in_reply_to,
            references,
            ordinary,
        } = input;
        let mut plan = Plan {
            context: None,
            preferred: ordinary,
            explicit: input.is_some(),
            parent: None,
        };
        let supplied = if let Some(input) = input {
            if input.is_null() {
                return Ok(plan);
            }
            let obj = input
                .as_object()
                .filter(|o| o.len() == 1)
                .ok_or_else(invalid)?;
            let text = obj
                .get("parentEmailId")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            let id = Uuid::parse_str(text).map_err(|_| invalid())?;
            if id.to_string() != text {
                return Err(invalid());
            }
            id
        } else {
            let Some(prior) = prior else { return Ok(plan) };
            let old: Value = prior.get("parsed");
            if super::threads::ids(&old, "inReplyTo") != in_reply_to
                || super::threads::ids(&old, "references") != references
            {
                return Ok(plan);
            }
            let Some(context) = prior.get::<Option<Value>, _>("reply_parent_context") else {
                return Ok(plan);
            };
            let id = context["parentEmailId"]
                .as_str()
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(ApiError::unavailable)?;
            plan.context = Some(context);
            id
        };
        let parent=sqlx::query("SELECT id,thread_id,blob_hash,size,parsed,header_cache_format FROM engine_emails WHERE id=$1 AND account_id=$2").bind(supplied).bind(account).fetch_optional(&mut **tx).await?;
        let Some(parent) = parent else {
            return if plan.explicit {
                Err(invalid())
            } else {
                Ok(plan)
            };
        };
        if parent.get::<i16, _>("header_cache_format") != 2 {
            return if plan.explicit {
                Err(invalid())
            } else {
                Ok(plan)
            };
        };
        let parsed: Value = parent.get("parsed");
        let chain = ancestry(&parsed).map_err(|_| invalid())?;
        if chain.0 != in_reply_to || chain.1 != references {
            if plan.explicit {
                return Err(invalid());
            }
            plan.context = None;
            return Ok(plan);
        }
        let hash: String = parent.get("blob_hash");
        let size: i64 = parent.get("size");
        let thread: Uuid = parent.get("thread_id");
        if let Some(saved) = &plan.context
            && (saved["parentBlobHash"] != hash
                || saved["parentSize"] != size
                || saved["parentThreadId"] != thread.to_string())
        {
            return Ok(plan);
        }
        let key = subject_key(tx, parsed["subject"].as_str().unwrap_or_default()).await?;
        plan.context = Some(
            json!({"version":1,"parentEmailId":supplied,"parentThreadId":thread,"parentBlobHash":hash,"parentSize":size,"parentSubjectHash":key}),
        );
        if subject_key(tx, subject).await? == key {
            plan.preferred = Some(thread);
        }
        plan.parent = Some((supplied, hash, size, thread));
        Ok(plan)
    }
    pub(super) async fn check_reply_plan(
        &self,
        tx: &mut Tx<'_>,
        account: Uuid,
        plan: &mut Plan,
        ordinary: Option<Uuid>,
    ) -> ApiResult<()> {
        if let Some((id, hash, size, thread)) = &plan.parent {
            let found:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM engine_emails WHERE id=$1 AND account_id=$2 AND blob_hash=$3 AND size=$4 AND thread_id=$5 AND header_cache_format=2)").bind(id).bind(account).bind(hash).bind(size).bind(thread).fetch_one(&mut **tx).await?;
            if !found {
                if plan.explicit {
                    return Err(invalid());
                }
                plan.preferred = ordinary;
            }
        }
        Ok(())
    }
    pub(super) async fn draft_context_projections(
        &self,
        tx: &mut Tx<'_>,
        account: Uuid,
        ids: &[Uuid],
    ) -> ApiResult<BTreeMap<Uuid, Value>> {
        let rows=sqlx::query("SELECT e.id,CASE WHEN e.keywords ? '$draft' AND e.reply_parent_context IS NOT NULL AND EXISTS(SELECT 1 FROM engine_emails p WHERE p.account_id=e.account_id AND p.id=(e.reply_parent_context->>'parentEmailId')::uuid AND p.thread_id=(e.reply_parent_context->>'parentThreadId')::uuid AND p.blob_hash=e.reply_parent_context->>'parentBlobHash' AND p.size=(e.reply_parent_context->>'parentSize')::bigint AND p.header_cache_format=2) THEN jsonb_build_object('parentEmailId',e.reply_parent_context->'parentEmailId') ELSE 'null'::jsonb END AS context FROM engine_emails e WHERE e.account_id=$1 AND e.id=ANY($2)").bind(account).bind(ids).fetch_all(&mut **tx).await?;
        Ok(rows
            .into_iter()
            .map(|r| (r.get("id"), r.get("context")))
            .collect())
    }
}
