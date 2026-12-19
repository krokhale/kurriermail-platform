//! Storage-only omission and explicitly scoped operator maintenance.
use super::error::{ApiError, ApiResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction, postgres::PgPoolOptions};
use std::{fs, path::PathBuf, time::Duration};
use uuid::Uuid;

pub const POLICY: &str = "omit-body-cache-v1";
const KEYS: [&str; 4] = ["bodyValues", "textBody", "htmlBody", "attachments"];
const MIGRATION: &str = include_str!("../../migrations/0008_body_cache_policy.sql");

pub(super) fn omit(metadata: &mut Value) {
    if let Some(object) = metadata.as_object_mut() {
        for key in KEYS {
            object.remove(key);
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Scope {
    pub application: String,
    pub tenant_id: Uuid,
    pub account_id: Uuid,
}
fn rejected(code: &'static str) -> ApiError {
    ApiError { status: 400, code }
}
fn validate(scope: &Scope) -> ApiResult<()> {
    if scope.application.is_empty()
        || scope.application.len() > 128
        || scope.application.chars().any(char::is_control)
    {
        return Err(ApiError::invalid());
    }
    Ok(())
}
async fn scope_exists(
    tx: &mut Transaction<'_, Postgres>,
    scope: &Scope,
    lock: bool,
) -> ApiResult<()> {
    let found = if lock {
        // Parent first, matching ordinary mail writes. SHARE also fences non-key
        // ownership changes; KEY SHARE alone would allow a tenant reassignment.
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM public.engine_tenants WHERE id=$1 AND application=$2 FOR SHARE",
        )
        .bind(scope.tenant_id)
        .bind(&scope.application)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| rejected("invalidScope"))?;
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM public.engine_accounts WHERE id=$1 AND tenant_id=$2 FOR SHARE",
        )
        .bind(scope.account_id)
        .bind(scope.tenant_id)
        .fetch_optional(&mut **tx)
        .await?
    } else {
        sqlx::query_scalar::<_,Uuid>("SELECT a.id FROM public.engine_accounts a JOIN public.engine_tenants t ON t.id=a.tenant_id WHERE a.id=$1 AND t.id=$2 AND t.application=$3")
            .bind(scope.account_id).bind(scope.tenant_id).bind(&scope.application).fetch_optional(&mut **tx).await?
    };
    found.ok_or_else(|| rejected("invalidScope"))?;
    Ok(())
}
async fn fence_active(tx: &mut Transaction<'_, Postgres>) -> ApiResult<bool> {
    let rows = sqlx::query(
        "SELECT version,checksum,success FROM public._sqlx_migrations ORDER BY version",
    )
    .fetch_all(&mut **tx)
    .await?;
    let expected = sqlx::migrate!();
    if rows.len() != expected.iter().count()
        || rows.iter().zip(expected.iter()).any(|(row, m)| {
            row.get::<i64, _>("version") != m.version
                || !row.get::<bool, _>("success")
                || row.get::<Vec<u8>, _>("checksum") != m.checksum.as_ref()
        })
    {
        return Ok(false);
    }
    let body = MIGRATION
        .split("$$")
        .nth(1)
        .ok_or_else(ApiError::unavailable)?;
    let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_catalog.pg_trigger t JOIN pg_catalog.pg_class c ON c.oid=t.tgrelid JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace JOIN pg_catalog.pg_proc p ON p.oid=t.tgfoid JOIN pg_catalog.pg_namespace pn ON pn.oid=p.pronamespace JOIN pg_catalog.pg_attribute a ON a.attrelid=c.oid AND a.attname='parsed' AND NOT a.attisdropped WHERE n.nspname='public' AND c.relname='engine_emails' AND t.tgname='engine_emails_omit_body_cache_v1' AND NOT t.tgisinternal AND t.tgenabled='O' AND t.tgtype=23 AND t.tgattr::text=a.attnum::text AND t.tgnargs=0 AND t.tgqual IS NULL AND pn.nspname='public' AND p.proname='engine_omit_body_cache_v1' AND p.pronargs=0 AND p.prorettype='pg_catalog.trigger'::regtype AND p.prosrc=$1 AND NOT p.prosecdef AND p.proconfig IS NULL)").bind(body).fetch_one(&mut **tx).await?;
    Ok(active)
}
fn safe(error: ApiError) -> ApiError {
    match error.code {
        "invalidRequest" | "invalidScope" | "unsupportedPolicy" | "unavailable" => error,
        _ => ApiError::unavailable(),
    }
}
pub async fn preview(pool: &PgPool, scope: &Scope) -> ApiResult<Value> {
    preview_inner(pool, scope).await.map_err(safe)
}
async fn preview_inner(pool: &PgPool, scope: &Scope) -> ApiResult<Value> {
    validate(scope)?;
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout='15s'")
        .execute(&mut *tx)
        .await?;
    scope_exists(&mut tx, scope, false).await?;
    let active = fence_active(&mut tx).await?;
    let row=sqlx::query("SELECT count(*) AS eligible,COALESCE(sum(octet_length(jsonb_send(parsed))),0)::bigint AS before,COALESCE(sum(octet_length(jsonb_send(parsed-$2::text[]))),0)::bigint AS after FROM public.engine_emails WHERE account_id=$1 AND parsed ?| $2::text[]").bind(scope.account_id).bind(KEYS.as_slice()).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(
        json!({"policy":POLICY,"mode":"preview","scope":scope,"writeFenceActive":active,"eligibleRows":row.get::<i64,_>("eligible"),"jsonbValueBytesBefore":row.get::<i64,_>("before"),"jsonbValueBytesAfter":row.get::<i64,_>("after")}),
    )
}
pub async fn apply(pool: &PgPool, scope: &Scope, limit: i64) -> ApiResult<Value> {
    apply_inner(pool, scope, limit).await.map_err(safe)
}
async fn apply_inner(pool: &PgPool, scope: &Scope, limit: i64) -> ApiResult<Value> {
    validate(scope)?;
    if !(1..=100).contains(&limit) {
        return Err(ApiError::invalid());
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout='5s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL lock_timeout='1s'")
        .execute(&mut *tx)
        .await?;
    scope_exists(&mut tx, scope, true).await?;
    // Hold the table's ordinary DML lock against trigger DDL until commit.
    sqlx::query("LOCK TABLE public.engine_emails IN ROW EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;
    if !fence_active(&mut tx).await? {
        return Err(rejected("unsupportedPolicy"));
    }
    let row=sqlx::query("WITH batch AS MATERIALIZED(SELECT id,account_id,blob_hash,size,octet_length(jsonb_send(parsed)) AS before FROM public.engine_emails WHERE account_id=$1 AND parsed ?| $2::text[] ORDER BY id LIMIT $3 FOR UPDATE SKIP LOCKED), changed AS(UPDATE public.engine_emails e SET parsed=e.parsed-$2::text[] FROM batch b WHERE e.id=b.id AND e.account_id=b.account_id AND e.blob_hash=b.blob_hash AND e.size=b.size RETURNING b.before,octet_length(jsonb_send(e.parsed)) AS after) SELECT count(*) AS changed,COALESCE(sum(before),0)::bigint AS before,COALESCE(sum(after),0)::bigint AS after FROM changed").bind(scope.account_id).bind(KEYS.as_slice()).bind(limit).fetch_one(&mut *tx).await?;
    let remaining: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM public.engine_emails WHERE account_id=$1 AND parsed ?| $2::text[]",
    )
    .bind(scope.account_id)
    .bind(KEYS.as_slice())
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(
        json!({"policy":POLICY,"mode":"apply","scope":scope,"rowsCompactedThisCall":row.get::<i64,_>("changed"),"jsonbValueBytesBefore":row.get::<i64,_>("before"),"jsonbValueBytesAfter":row.get::<i64,_>("after"),"eligibleRowsRemaining":remaining,"outcome":if remaining==0{"complete"}else{"more"}}),
    )
}
pub async fn run_cli(args: &[String]) -> ApiResult<Value> {
    let (mode, rest) = args.split_first().ok_or_else(ApiError::invalid)?;
    if !matches!(mode.as_str(), "preview" | "apply") {
        return Err(ApiError::invalid());
    }
    let mut scope_path = None;
    let mut limit = None;
    for pair in rest.chunks(2) {
        let [flag, value] = pair else {
            return Err(ApiError::invalid());
        };
        match flag.as_str() {
            "--scope-file" if scope_path.is_none() => scope_path = Some(PathBuf::from(value)),
            "--limit" if mode == "apply" && limit.is_none() => {
                limit = Some(value.parse::<i64>().map_err(|_| ApiError::invalid())?)
            }
            _ => return Err(ApiError::invalid()),
        }
    }
    let limit = limit.unwrap_or(100);
    if !(1..=100).contains(&limit) {
        return Err(ApiError::invalid());
    }
    let path = scope_path.ok_or_else(ApiError::invalid)?;
    let metadata = fs::symlink_metadata(&path).map_err(|_| ApiError::invalid())?;
    if !metadata.is_file() || metadata.len() > 4096 {
        return Err(ApiError::invalid());
    }
    let scope: Scope = serde_json::from_slice(&fs::read(path).map_err(|_| ApiError::invalid())?)
        .map_err(|_| ApiError::invalid())?;
    validate(&scope)?;
    let database = super::runtime::database_url()?;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(5))
        .connect(database.trim())
        .await?;
    if mode == "preview" {
        preview(&pool, &scope).await
    } else {
        apply(&pool, &scope, limit).await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn omission_preserves_all_other_values_and_existing_rejections() {
        let mut original = json!({"preview":"unchanged","hasAttachment":true,"subject":"legacy","unknown":{"bodyValues":"nested-kept"},"bodyStructure":{"keep":true},"bodyValues":null,"textBody":[],"htmlBody":{},"attachments":"old"});
        let expected = json!({"preview":"unchanged","hasAttachment":true,"subject":"legacy","unknown":{"bodyValues":"nested-kept"},"bodyStructure":{"keep":true}});
        omit(&mut original);
        assert_eq!(original, expected);
        omit(&mut original);
        assert_eq!(original, expected);
        for mut value in [Value::Null, json!([]), json!("invalid")] {
            let before = value.clone();
            omit(&mut value);
            assert_eq!(value, before);
        }
    }
}

#[cfg(test)]
#[path = "body_cache_bench.rs"]
mod bench;
