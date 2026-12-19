//! Explicit scoped reconstruction. No migrations, boot repair or provider tasks.
use super::{
    body_cache::Scope,
    error::{ApiError, ApiResult},
    header_cache::FIELDS,
    header_projection::Block,
};
use crate::{mime::WorkBudget, object::ObjectStore};
use serde_json::{Map, Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction, postgres::PgPoolOptions};
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use uuid::Uuid;
type Tx<'a> = Transaction<'a, Postgres>;
const POLICY: &str = "canonical-header-cache-v2";
const MIGRATION: &str = include_str!("../../migrations/0009_canonical_header_cache.sql");

#[derive(Debug)]
pub struct Failure {
    pub receipt: Option<Value>,
    pub error: ApiError,
}
impl From<ApiError> for Failure {
    fn from(error: ApiError) -> Self {
        Self {
            receipt: None,
            error,
        }
    }
}
impl From<sqlx::Error> for Failure {
    fn from(_: sqlx::Error) -> Self {
        ApiError::unavailable().into()
    }
}
fn rejected(code: &'static str) -> ApiError {
    ApiError { status: 400, code }
}
async fn scope_exists(tx: &mut Tx<'_>, scope: &Scope, lock: bool) -> ApiResult<()> {
    if scope.application.is_empty()
        || scope.application.len() > 128
        || scope.application.chars().any(char::is_control)
    {
        return Err(ApiError::invalid());
    }
    if lock {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM engine_tenants WHERE id=$1 AND application=$2 FOR SHARE",
        )
        .bind(scope.tenant_id)
        .bind(&scope.application)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| rejected("invalidScope"))?;
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM engine_accounts WHERE id=$1 AND tenant_id=$2 FOR SHARE",
        )
        .bind(scope.account_id)
        .bind(scope.tenant_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| rejected("invalidScope"))?;
    } else {
        sqlx::query_scalar::<_,Uuid>("SELECT a.id FROM engine_accounts a JOIN engine_tenants t ON t.id=a.tenant_id WHERE a.id=$1 AND t.id=$2 AND t.application=$3").bind(scope.account_id).bind(scope.tenant_id).bind(&scope.application).fetch_optional(&mut **tx).await?.ok_or_else(||rejected("invalidScope"))?;
    }
    Ok(())
}
async fn history(tx: &mut Tx<'_>) -> ApiResult<i64> {
    let rows = sqlx::query(
        "SELECT version,checksum,success FROM public._sqlx_migrations ORDER BY version",
    )
    .fetch_all(&mut **tx)
    .await?;
    let expected = sqlx::migrate!();
    if !matches!(rows.len(), 8 | 9)
        || rows.iter().zip(expected.iter()).any(|(r, m)| {
            r.get::<i64, _>("version") != m.version
                || !r.get::<bool, _>("success")
                || r.get::<Vec<u8>, _>("checksum") != m.checksum.as_ref()
        })
    {
        return Err(rejected("unsupportedPolicy"));
    }
    Ok(rows.len() as i64)
}
async fn fence(tx: &mut Tx<'_>) -> ApiResult<bool> {
    if history(tx).await? != 9 {
        return Ok(false);
    }
    for function in MIGRATION.split("CREATE FUNCTION ").skip(1) {
        let name = function
            .split('(')
            .next()
            .ok_or_else(ApiError::unavailable)?;
        let body = function
            .split("AS $$")
            .nth(1)
            .and_then(|s| s.split("$$").next())
            .ok_or_else(ApiError::unavailable)?;
        let guard = name == "engine_header_cache_guard_v2";
        let legacy = name == "engine_legacy_sent_at_seconds_v1";
        let id = name == "engine_operational_message_id_v1";
        let fingerprint = name == "engine_header_cache_fingerprint_v2";
        let language = if guard || id || name == "engine_header_operational_facts_v1" {
            "plpgsql"
        } else {
            "sql"
        };
        let signature = format!(
            "public.{name}{}",
            if guard {
                "()"
            } else if fingerprint {
                "(uuid,uuid,text,bigint,uuid,smallint,jsonb,jsonb,bigint,integer,jsonb)"
            } else if id {
                "(text)"
            } else {
                "(jsonb)"
            }
        );
        let valid:bool=sqlx::query_scalar("SELECT count(*)=1 AND COALESCE(bool_and(p.prosrc=$2 AND NOT p.prosecdef AND p.proconfig IS NULL AND p.provolatile::text=$3 AND p.proparallel::text=$4 AND p.proisstrict=$5 AND l.lanname=$6 AND p.oid=to_regprocedure($7)),false) FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace JOIN pg_catalog.pg_language l ON l.oid=p.prolang WHERE n.nspname='public' AND p.proname=$1").bind(name).bind(body).bind(if guard{"v"}else if legacy{"s"}else{"i"}).bind(if guard{"u"}else{"s"}).bind(id||legacy).bind(language).bind(signature).fetch_one(&mut **tx).await?;
        if !valid {
            return Ok(false);
        }
    }
    let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_catalog.pg_trigger t JOIN pg_catalog.pg_class c ON c.oid=t.tgrelid JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace JOIN pg_catalog.pg_proc p ON p.oid=t.tgfoid WHERE n.nspname='public' AND c.relname='engine_emails' AND t.tgname='engine_emails_header_cache_v2' AND NOT t.tgisinternal AND t.tgenabled='O' AND t.tgtype=23 AND t.tgnargs=0 AND t.tgqual IS NULL AND p.oid='public.engine_header_cache_guard_v2()'::regprocedure AND t.tgattr::text=(SELECT string_agg(a.attnum::text,' ' ORDER BY x.ordinality) FROM unnest(ARRAY['parsed','header_cache_format','header_operational_facts','id','account_id','blob_hash','size','thread_id','sent_at_sort_seconds','sent_at_sort_nanos','reply_parent_context','header_cache_fingerprint']) WITH ORDINALITY x(name,ordinality) JOIN pg_catalog.pg_attribute a ON a.attrelid=c.oid AND a.attname=x.name AND NOT a.attisdropped))").fetch_one(&mut **tx).await?;
    Ok(active)
}
pub async fn preview(pool: &PgPool, scope: &Scope) -> ApiResult<Value> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout='15s'")
        .execute(&mut *tx)
        .await?;
    scope_exists(&mut tx, scope, false).await?;
    let version = history(&mut tx).await?;
    let active = if version == 9 {
        fence(&mut tx).await?
    } else {
        false
    };
    let counts = if version == 8 {
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM engine_emails WHERE account_id=$1")
            .bind(scope.account_id)
            .fetch_one(&mut *tx)
            .await?;
        [n, 0, 0]
    } else {
        let r=sqlx::query("SELECT count(*) FILTER(WHERE header_cache_format=0) AS a,count(*) FILTER(WHERE header_cache_format=1) AS b,count(*) FILTER(WHERE header_cache_format=2) AS c FROM engine_emails WHERE account_id=$1").bind(scope.account_id).fetch_one(&mut *tx).await?;
        [r.get("a"), r.get("b"), r.get("c")]
    };
    tx.commit().await?;
    Ok(
        json!({"policy":POLICY,"mode":"preview","scope":scope,"writeFenceActive":active,"rowsByFormat":{"legacy0":counts[0],"legacy1":counts[1],"canonical2":counts[2]},"remainingRows":counts[0]+counts[1]}),
    )
}
#[derive(Default)]
struct Progress {
    attempted: i64,
    committed: i64,
    visible: i64,
    changed: i64,
    busy: i64,
    missing: i64,
    invalid: i64,
    headers: i64,
    large: i64,
    loads: i64,
    bytes: i64,
    work: usize,
    last: Option<Uuid>,
    next: Option<Uuid>,
    remaining: Option<i64>,
    uncertain: bool,
}
impl Progress {
    fn receipt(&self, scope: &Scope, stop: &str, error: Option<&str>) -> Value {
        json!({"policy":POLICY,"mode":"apply","scope":scope,"attemptedRows":self.attempted,"committedRows":self.committed,"viewChangedRows":self.visible,"skipped":{"changed":self.changed,"busy":self.busy},"unresolved":{"missingSource":self.missing,"invalidSource":self.invalid,"invalidHeaders":self.headers,"headerTooLarge":self.large},"rawLoadsAttempted":self.loads,"validatedSourceBytes":self.bytes,"workBytes":self.work,"lastAttempted":self.last,"nextAfter":self.next,"remainingRows":self.remaining,"commitUncertain":self.uncertain,"stopReason":stop,"outcome":if error.is_some(){"error"}else if stop=="complete"{"complete"}else{"more"},"errorCode":error})
    }
}
fn visible_equal(parsed: &Value, canonical: &Map<String, Value>) -> bool {
    FIELDS.into_iter().all(|field| match parsed.get(field) {
        Some(value) => canonical.get(field) == Some(value),
        None => {
            ["subject", "messageId", "inReplyTo", "references", "sentAt"].contains(&field)
                && canonical.get(field).is_some_and(Value::is_null)
        }
    })
}
struct Prepared {
    fields: Map<String, Value>,
    tuple: Option<(i64, i32)>,
}
async fn final_count(pool: &PgPool, scope: &Scope) -> ApiResult<i64> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout='5s'")
        .execute(&mut *tx)
        .await?;
    scope_exists(&mut tx, scope, false).await?;
    let n = sqlx::query_scalar(
        "SELECT count(*) FROM engine_emails WHERE account_id=$1 AND header_cache_format<2",
    )
    .bind(scope.account_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(n)
}
pub async fn apply(
    pool: &PgPool,
    scope: &Scope,
    objects: Arc<dyn ObjectStore>,
    limit: i64,
    after: Option<Uuid>,
) -> Result<Value, Failure> {
    if !(1..=10).contains(&limit) {
        return Err(ApiError::invalid().into());
    }
    let mut p = Progress {
        next: after,
        ..Progress::default()
    };
    // All preflight errors occur before row progress and return no success receipt.
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout='5s'")
        .execute(&mut *tx)
        .await?;
    scope_exists(&mut tx, scope, false).await?;
    if !fence(&mut tx).await? {
        return Err(rejected("unsupportedPolicy").into());
    }
    let candidates=sqlx::query("SELECT id,blob_hash,size,thread_id FROM engine_emails WHERE account_id=$1 AND header_cache_format<2 AND ($2::uuid IS NULL OR id>$2) ORDER BY id LIMIT $3").bind(scope.account_id).bind(after).bind(limit).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    let slots = Arc::new(tokio::sync::Semaphore::new(4));
    let mut work = WorkBudget::new();
    let mut cache: Option<(String, Option<Prepared>, &'static str)> = None;
    let mut stop = "passEnd";
    let result:ApiResult<()>=async {
        for candidate in &candidates {
            let id:Uuid=candidate.get("id");let hash:String=candidate.get("blob_hash");let size:i64=candidate.get("size");
            if cache.as_ref().is_some_and(|(key,_,_)|key!=&hash){stop="sourceBudget";break;}
            // Fetch at most one bounded legacy JSON snapshot at a time, rather
            // than materializing ten possibly large TOAST values before charging.
            let mut snapshot=pool.begin().await?;
            sqlx::query("SET TRANSACTION READ ONLY").execute(&mut *snapshot).await?;
            sqlx::query("SET LOCAL statement_timeout='5s'").execute(&mut *snapshot).await?;
            scope_exists(&mut snapshot,scope,false).await?;
            let remaining=(67108864-work.spent()) as i64;
            let row=sqlx::query("WITH source AS MATERIALIZED(SELECT *,octet_length(jsonb_send(parsed))::bigint+COALESCE(octet_length(jsonb_send(header_operational_facts)),0)::bigint AS cache_bytes FROM engine_emails WHERE id=$1 AND account_id=$2 AND blob_hash=$3 AND size=$4 AND thread_id=$6 AND header_cache_format<2) SELECT id,blob_hash,size,thread_id,header_cache_format,sha256(jsonb_send(parsed)) AS parsed_digest,sha256(jsonb_send(header_operational_facts)) AS facts_digest,header_cache_fingerprint,cache_bytes,CASE WHEN cache_bytes<=$5 THEN parsed END AS parsed,CASE WHEN cache_bytes<=$5 THEN engine_legacy_sent_at_seconds_v1(parsed->'sentAt') END AS effective_seconds FROM source").bind(id).bind(scope.account_id).bind(&hash).bind(size).bind(remaining).bind(candidate.get::<Uuid,_>("thread_id")).fetch_optional(&mut *snapshot).await?;
            snapshot.commit().await?;
            let Some(row)=row else {p.last=Some(id);p.attempted+=1;p.changed+=1;p.next=Some(id);continue;};
            let Some(old)=row.get::<Option<Value>,_>("parsed") else {stop="workBudget";break;};
            work.charge(row.get::<i64,_>("cache_bytes") as usize).map_err(|_|ApiError::unavailable())?;
            p.last=Some(id);p.attempted+=1;
            if cache.is_none(){
                p.loads+=1;
                let lease=Arc::new(slots.clone().acquire_owned().await.map_err(|_|ApiError::unavailable())?);
                let bytes=objects.load(&hash,lease.clone()).await.map_err(|_|ApiError::unavailable())?;
                let (prepared,reason)=if let Some(bytes)=bytes {
                    if bytes.len()>crate::blob::MAX_BLOB || crate::blob::validate(&hash,Some(&bytes)).is_err(){(None,"invalidSource")}
                    else {
                        p.bytes+=bytes.len() as i64;
                        let job_work=std::mem::replace(&mut work,WorkBudget::new());
                        let (task,returned)=tokio::task::spawn_blocking(move ||{
                            let _lease=lease;let mut work=job_work;
                            let headers=crate::mime::split(&bytes).0;
                            let result=if headers.len()>65536 || headers.iter().filter(|&&b|b==b'\n').count()>1024 {Err("headerTooLarge")}
                            else if work.charge(bytes.len()).is_err(){Err("workBudget")}
                            else {Block::parse(&bytes,&mut work).and_then(|b|b.conveniences(&mut work)).map(|projection|Prepared{fields:projection.fields,tuple:projection.date}).map_err(|e|if e.code=="tooLarge"{"workBudget"}else{"invalidHeaders"})};
                            (result,work)
                        }).await.map_err(|_|ApiError::unavailable())?;
                        work=returned;
                        match task {Ok(value)=>(Some(value),""),Err(reason)=>(None,reason)}
                    }
                }else{(None,"missingSource")};
                cache=Some((hash.clone(),prepared,reason));
            }
            let (_,prepared,reason)=cache.as_ref().expect("loaded once");
            if *reason=="workBudget"{p.attempted-=1;p.last=p.next;stop="workBudget";break;}
            if let Some(prepared)=prepared {
                // The immutable hash can be reused, but every origin size and
                // prior association is separately checked before committing.
                if size!=p.bytes {p.invalid+=1;p.next=Some(id);continue;}
                let charged=serde_json::to_vec(&prepared.fields).map_err(|_|ApiError::unavailable())?.len();
                if work.charge(charged).is_err(){p.attempted-=1;p.last=p.next;stop="workBudget";break;}
                let mut tx=pool.begin().await?;
                sqlx::query("SET LOCAL statement_timeout='5s'").execute(&mut *tx).await?;
                sqlx::query("SET LOCAL lock_timeout='1s'").execute(&mut *tx).await?;
                scope_exists(&mut tx,scope,true).await?;
                sqlx::query("LOCK TABLE engine_emails IN ROW EXCLUSIVE MODE").execute(&mut *tx).await?;
                if !fence(&mut tx).await?{return Err(rejected("unsupportedPolicy"));}
                // Only a Boolean crosses the final locking boundary. Whole-
                // cache/fact equality stays in PostgreSQL, so a concurrent
                // unknown-field enlargement cannot trigger another JSON transfer.
                let live=sqlx::query("SELECT header_cache_format=$3 AND blob_hash=$4 AND size=$5 AND thread_id=$6 AND sha256(jsonb_send(parsed))=$7 AND sha256(jsonb_send(header_operational_facts)) IS NOT DISTINCT FROM $8 AND header_cache_fingerprint IS NOT DISTINCT FROM $9 AS matches FROM engine_emails WHERE id=$1 AND account_id=$2 FOR UPDATE SKIP LOCKED").bind(id).bind(scope.account_id).bind(row.get::<i16,_>("header_cache_format")).bind(&hash).bind(size).bind(row.get::<Uuid,_>("thread_id")).bind(row.get::<Vec<u8>,_>("parsed_digest")).bind(row.get::<Option<Vec<u8>>,_>("facts_digest")).bind(row.get::<Option<Vec<u8>>,_>("header_cache_fingerprint")).fetch_optional(&mut *tx).await?;
                let Some(live)=live else {
                    let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM engine_emails WHERE id=$1 AND account_id=$2)").bind(id).bind(scope.account_id).fetch_one(&mut *tx).await?;
                    if exists{p.busy+=1;}else{p.changed+=1;}
                    tx.commit().await?;p.next=Some(id);continue;
                };
                if !live.get::<bool,_>("matches") {p.changed+=1;tx.commit().await?;p.next=Some(id);continue;}
                let old_tuple=row.get::<Option<i64>,_>("effective_seconds").map(|s|(s,0));
                let view_changed=!visible_equal(&old,&prepared.fields) || old_tuple!=prepared.tuple;
                let seconds=prepared.tuple.map(|v|v.0);let nanos=prepared.tuple.map(|v|v.1);
                sqlx::query("UPDATE engine_emails SET parsed=parsed||$3::jsonb,header_cache_format=2,header_operational_facts=COALESCE(header_operational_facts,engine_header_operational_facts_v1(parsed)),sent_at_sort_seconds=$4,sent_at_sort_nanos=$5,header_cache_fingerprint=engine_header_cache_fingerprint_v2(id,account_id,blob_hash,size,thread_id,2::smallint,parsed||$3::jsonb,COALESCE(header_operational_facts,engine_header_operational_facts_v1(parsed)),$4,$5,reply_parent_context) WHERE id=$1 AND account_id=$2").bind(id).bind(scope.account_id).bind(Value::Object(prepared.fields.clone())).bind(seconds).bind(nanos).execute(&mut *tx).await?;
                if view_changed {super::store::Kernel::changes(&mut tx,scope.account_id,&[("Email",id,"updated")]).await?;}
                if tx.commit().await.is_err(){p.uncertain=true;return Err(ApiError::unavailable());}
                p.committed+=1;if view_changed{p.visible+=1;}
            }else{match *reason{"missingSource"=>p.missing+=1,"invalidSource"=>p.invalid+=1,"headerTooLarge"=>p.large+=1,_=>p.headers+=1};}
            p.next=Some(id);
        }
        Ok(())
    }.await;
    p.work = work.spent();
    let counted = final_count(pool, scope).await;
    if let Ok(n) = counted {
        p.remaining = Some(n);
    }
    if let Err(error) = result.and(counted.map(|_| ())) {
        let error = match error.code {
            "unsupportedPolicy" | "invalidScope" => error,
            _ => ApiError::unavailable(),
        };
        return Err(Failure {
            receipt: Some(p.receipt(scope, "error", Some(error.code))),
            error,
        });
    }
    if p.remaining == Some(0) {
        stop = "complete";
        p.next = None;
    } else if stop == "passEnd" && candidates.len() == limit as usize {
        stop = "batchLimit";
    } else if stop == "passEnd" {
        p.next = None;
    }
    Ok(p.receipt(scope, stop, None))
}

fn private_json(path: &Path) -> ApiResult<Vec<u8>> {
    let meta = fs::symlink_metadata(path).map_err(|_| ApiError::invalid())?;
    if !meta.is_file() || meta.len() > 4096 || meta.permissions().mode() & 0o077 != 0 {
        return Err(ApiError::invalid());
    }
    fs::read(path).map_err(|_| ApiError::invalid())
}
pub async fn run_cli(args: &[String]) -> Result<Value, Failure> {
    let (mode, rest) = args.split_first().ok_or_else(ApiError::invalid)?;
    if !matches!(mode.as_str(), "preview" | "apply") {
        return Err(ApiError::invalid().into());
    }
    let mut path = None;
    let mut limit = None;
    let mut after = None;
    for pair in rest.chunks(2) {
        let [flag, value] = pair else {
            return Err(ApiError::invalid().into());
        };
        match flag.as_str() {
            "--scope-file" if path.is_none() => path = Some(PathBuf::from(value)),
            "--limit" if mode == "apply" && limit.is_none() => {
                limit = Some(value.parse::<i64>().map_err(|_| ApiError::invalid())?)
            }
            "--after" if mode == "apply" && after.is_none() => {
                let id = Uuid::parse_str(value).map_err(|_| ApiError::invalid())?;
                if id.to_string() != *value {
                    return Err(ApiError::invalid().into());
                }
                after = Some(id);
            }
            _ => return Err(ApiError::invalid().into()),
        }
    }
    let scope: Scope = serde_json::from_slice(&private_json(&path.ok_or_else(ApiError::invalid)?)?)
        .map_err(|_| ApiError::invalid())?;
    let limit = limit.unwrap_or(10);
    if !(1..=10).contains(&limit) {
        return Err(ApiError::invalid().into());
    }
    let database = super::runtime::database_url()?;
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_secs(5))
        .connect(database.trim())
        .await?;
    if mode == "preview" {
        return preview(&pool, &scope).await.map_err(Failure::from);
    }
    // Check schema/scope before constructing clients. This does not migrate or
    // create application/storage rows and loads no Auth/SES configuration.
    let info = preview(&pool, &scope).await?;
    if info["writeFenceActive"] != true {
        return Err(rejected("unsupportedPolicy").into());
    }
    if env::var_os("KURRIER_ENGINE_OBJECT_CONFIG").is_none()
        && env::var("MAIL_ENGINE_BLOB_BACKEND")
            .as_deref()
            .unwrap_or("filesystem")
            == "filesystem"
    {
        let data = env::var_os("MAIL_ENGINE_DATA").ok_or_else(ApiError::invalid)?;
        fs::canonicalize(PathBuf::from(data).join("blobs"))
            .map_err(|_| rejected("storageMismatch"))?;
    }
    let (objects, identity) = super::runtime::configured_objects().await?;
    let actual: Option<String> = sqlx::query_scalar(
        "SELECT identity FROM engine_storage_configuration WHERE application=$1",
    )
    .bind(&scope.application)
    .fetch_optional(&pool)
    .await?;
    if actual.as_deref() != Some(&identity) {
        return Err(rejected("storageMismatch").into());
    }
    apply(&pool, &scope, objects, limit, after).await
}
