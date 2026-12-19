//! Explicit synthetic capacity measurements; never operates on a service database.
use super::*;
use std::{env, time::Instant};

async fn measure(pool: &PgPool, table: &str) -> Value {
    // The two names are fixed benchmark tables, never operator input.
    let query = match table {
        "cache_legacy_bench" => {
            "SELECT cohort,count(*) AS rows,sum(pg_column_size(parsed))::bigint AS stored,sum(octet_length(jsonb_send(parsed)))::bigint AS transferred FROM cache_legacy_bench GROUP BY cohort ORDER BY cohort"
        }
        "cache_compact_bench" => {
            "SELECT cohort,count(*) AS rows,sum(pg_column_size(parsed))::bigint AS stored,sum(octet_length(jsonb_send(parsed)))::bigint AS transferred FROM cache_compact_bench GROUP BY cohort ORDER BY cohort"
        }
        _ => unreachable!(),
    };
    let cohorts = sqlx::query(sqlx::AssertSqlSafe(query)).fetch_all(pool).await.unwrap().into_iter().map(|r|json!({"cohort":r.get::<String,_>("cohort"),"rows":r.get::<i64,_>("rows"),"storedParsedBytes":r.get::<i64,_>("stored"),"jsonbValueBytes":r.get::<i64,_>("transferred")})).collect::<Vec<_>>();
    let r=sqlx::query("SELECT pg_relation_size(c.oid)::bigint AS heap,pg_total_relation_size(c.reltoastrelid)::bigint AS toast,pg_indexes_size(c.oid)::bigint AS indexes,pg_total_relation_size(c.oid)::bigint AS total FROM pg_class c WHERE c.oid=$1::regclass").bind(table).fetch_one(pool).await.unwrap();
    json!({"cohorts":cohorts,"heapBytes":r.get::<i64,_>("heap"),"toastTotalBytes":r.get::<i64,_>("toast"),"indexBytes":r.get::<i64,_>("indexes"),"totalBytes":r.get::<i64,_>("total")})
}
async fn plan(pool: &PgPool, query: &'static str, account: Uuid) -> Value {
    sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(query))
        .bind(account)
        .fetch_one(pool)
        .await
        .unwrap()
}
#[tokio::test]
#[ignore = "requires fresh engine_cache_benchmark_test_* DB via KURRIER_ENGINE_TEST_DATABASE_URL_FILE"]
async fn synthetic_transfer_toast_and_remaining_count_measurements() {
    let url =
        fs::read_to_string(env::var("KURRIER_ENGINE_TEST_DATABASE_URL_FILE").unwrap()).unwrap();
    let parsed = url::Url::parse(url.trim()).unwrap();
    assert!(
        matches!(parsed.host_str(), Some("127.0.0.1" | "localhost"))
            && parsed.path().starts_with("/engine_cache_benchmark_test_")
    );
    let pool = PgPool::connect(url.trim()).await.unwrap();
    sqlx::migrate!().run(&pool).await.unwrap();
    let mut random = 0x654321abcdefu64;
    let mut varied = String::new();
    while varied.len() < 70_000 {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        varied.push(char::from_u32(0x400 + (random % 0x3000) as u32).unwrap());
    }
    let mut many = String::from("Content-Type: multipart/mixed; boundary=bench\r\n\r\n");
    for i in 0..100 {
        many.push_str(&format!("--bench\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"synthetic-{i}.bin\"\r\n\r\nx\r\n"));
    }
    many.push_str("--bench--\r\n");
    let fixtures = [
        (
            "short",
            String::from("Content-Type: text/plain; charset=utf-8\r\n\r\nShort synthetic body."),
        ),
        (
            "compressible",
            format!(
                "Content-Type: text/plain; charset=utf-8\r\n\r\n{}",
                "a".repeat(70_000)
            ),
        ),
        (
            "varied_utf8",
            format!("Content-Type: text/plain; charset=utf-8\r\n\r\n{varied}"),
        ),
        (
            "attachment",
            String::from(
                "Content-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"fixture.bin\"\r\n\r\nbytes",
            ),
        ),
        ("empty", String::from("Content-Type: text/plain\r\n\r\n")),
        ("many_parts", many),
    ];
    sqlx::raw_sql("CREATE TABLE cache_legacy_bench(LIKE engine_emails INCLUDING ALL); ALTER TABLE cache_legacy_bench ADD COLUMN cohort text; CREATE TABLE cache_compact_bench(LIKE cache_legacy_bench INCLUDING ALL);").execute(&pool).await.unwrap();
    let account = Uuid::new_v4();
    let tenant = Uuid::new_v4();
    let application = format!("cache-bench-{}", Uuid::new_v4());
    sqlx::query("INSERT INTO engine_applications(id) VALUES($1)")
        .bind(&application)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO engine_tenants(id,application,external_key,display_name,active) VALUES($1,$2,'bench','Synthetic',true)").bind(tenant).bind(&application).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO engine_accounts(id,tenant_id,external_key,display_name,active) VALUES($1,$2,'bench','Synthetic',true)").bind(account).bind(tenant).execute(&pool).await.unwrap();
    let mut write = Vec::new();
    let mut tx = pool.begin().await.unwrap();
    for (cohort, raw) in fixtures {
        let full = super::super::content::parsed_metadata(raw.as_bytes()).unwrap();
        let mut compact = full.clone();
        omit(&mut compact);
        write.push(json!({"cohort":cohort,"rustJsonParameterBytesBefore":serde_json::to_vec(&full).unwrap().len(),"rustJsonParameterBytesAfter":serde_json::to_vec(&compact).unwrap().len()}));
        for _ in 0..128 {
            let id = Uuid::new_v4();
            let thread = Uuid::new_v4();
            sqlx::query("INSERT INTO cache_legacy_bench(id,account_id,blob_hash,size,received_at,thread_id,parsed,cohort) VALUES($1,$2,$3,$4,'2026-01-01T00:00:00Z',$5,$6,$7)").bind(id).bind(account).bind("a".repeat(64)).bind(raw.len() as i64).bind(thread).bind(&full).bind(cohort).execute(&mut *tx).await.unwrap();
            sqlx::query("INSERT INTO cache_compact_bench(id,account_id,blob_hash,size,received_at,thread_id,parsed,cohort) VALUES($1,$2,$3,$4,'2026-01-01T00:00:00Z',$5,$6,$7)").bind(id).bind(account).bind("a".repeat(64)).bind(raw.len() as i64).bind(thread).bind(&compact).bind(cohort).execute(&mut *tx).await.unwrap();
        }
    }
    tx.commit().await.unwrap();
    // Same columns, constraints, compression and index definitions; LIKE never copies triggers.
    let attributes:Value=sqlx::query_scalar("SELECT jsonb_agg(jsonb_build_array(attname,attstorage,attcompression) ORDER BY attnum) FROM pg_attribute WHERE attrelid='cache_legacy_bench'::regclass AND attnum>0 AND NOT attisdropped").fetch_one(&pool).await.unwrap();
    let compact_attributes:Value=sqlx::query_scalar("SELECT jsonb_agg(jsonb_build_array(attname,attstorage,attcompression) ORDER BY attnum) FROM pg_attribute WHERE attrelid='cache_compact_bench'::regclass AND attnum>0 AND NOT attisdropped").fetch_one(&pool).await.unwrap();
    assert_eq!(attributes, compact_attributes);
    let old = measure(&pool, "cache_legacy_bench").await;
    let new = measure(&pool, "cache_compact_bench").await;
    // An intentionally legacy population exists ONLY in this disposable database.
    sqlx::raw_sql("ALTER TABLE engine_emails DISABLE TRIGGER engine_emails_omit_body_cache_v1; ALTER TABLE engine_emails DISABLE TRIGGER engine_emails_header_cache_v2; INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,parsed) SELECT id,account_id,blob_hash,size,received_at,thread_id,parsed FROM cache_legacy_bench; ALTER TABLE engine_emails ENABLE TRIGGER engine_emails_header_cache_v2; ALTER TABLE engine_emails ENABLE TRIGGER engine_emails_omit_body_cache_v1; ANALYZE engine_emails;").execute(&pool).await.unwrap();
    let count_before=plan(&pool,"EXPLAIN(ANALYZE,BUFFERS,WAL,FORMAT JSON) SELECT count(*) FROM engine_emails WHERE account_id=$1 AND parsed ?| ARRAY['bodyValues','textBody','htmlBody','attachments']",account).await;
    // Profile one committed batch with the same locked CTE; all work is disposable.
    let mut explain = pool.begin().await.unwrap();
    let batch_plan:Value=sqlx::query_scalar("EXPLAIN(ANALYZE,BUFFERS,WAL,FORMAT JSON) WITH batch AS MATERIALIZED(SELECT id,account_id,blob_hash,size,octet_length(jsonb_send(parsed)) AS before FROM engine_emails WHERE account_id=$1 AND parsed ?| ARRAY['bodyValues','textBody','htmlBody','attachments'] ORDER BY id LIMIT 100 FOR UPDATE SKIP LOCKED), changed AS(UPDATE engine_emails e SET parsed=e.parsed-ARRAY['bodyValues','textBody','htmlBody','attachments'] FROM batch b WHERE e.id=b.id AND e.account_id=b.account_id AND e.blob_hash=b.blob_hash AND e.size=b.size RETURNING b.before,octet_length(jsonb_send(e.parsed)) AS after) SELECT count(*),sum(before),sum(after) FROM changed").bind(account).fetch_one(&mut *explain).await.unwrap();
    explain.commit().await.unwrap();
    let scope = Scope {
        application,
        tenant_id: tenant,
        account_id: account,
    };
    let mut batches = Vec::new();
    for limit in [1, 10, 100] {
        let start = Instant::now();
        let receipt = apply(&pool, &scope, limit).await.unwrap();
        assert_eq!(receipt["rowsCompactedThisCall"], limit);
        batches.push(json!({"limit":limit,"durationMs":start.elapsed().as_secs_f64()*1000.0,"receiptCounts":{"changed":receipt["rowsCompactedThisCall"],"remaining":receipt["eligibleRowsRemaining"]}}));
    }
    loop {
        let start = Instant::now();
        let receipt = apply(&pool, &scope, 100).await.unwrap();
        batches.push(json!({"limit":100,"durationMs":start.elapsed().as_secs_f64()*1000.0,"receiptCounts":{"changed":receipt["rowsCompactedThisCall"],"remaining":receipt["eligibleRowsRemaining"]}}));
        if receipt["outcome"] == "complete" {
            break;
        }
    }
    let count_after=plan(&pool,"EXPLAIN(ANALYZE,BUFFERS,WAL,FORMAT JSON) SELECT count(*) FROM engine_emails WHERE account_id=$1 AND parsed ?| ARRAY['bodyValues','textBody','htmlBody','attachments']",account).await;
    let start = Instant::now();
    let empty = apply(&pool, &scope, 100).await.unwrap();
    let empty_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(empty["rowsCompactedThisCall"], 0);
    let rewrite=sqlx::query("SELECT pg_relation_size('engine_emails')::bigint AS heap,pg_total_relation_size('engine_emails')::bigint AS total").fetch_one(&pool).await.unwrap();
    sqlx::raw_sql("VACUUM(ANALYZE) engine_emails")
        .execute(&pool)
        .await
        .unwrap();
    let vacuum=sqlx::query("SELECT pg_relation_size('engine_emails')::bigint AS heap,pg_total_relation_size('engine_emails')::bigint AS total").fetch_one(&pool).await.unwrap();
    let version: String = sqlx::query_scalar("SHOW server_version")
        .fetch_one(&pool)
        .await
        .unwrap();
    let compression: String = sqlx::query_scalar("SHOW default_toast_compression")
        .fetch_one(&pool)
        .await
        .unwrap();
    // No IDs, bodies, headers, connection strings or object references in this receipt.
    let receipt = json!({"policy":POLICY,"postgres":version,"compression":compression,"rowsPerCohort":128,"cohortCount":6,"columnStorage":attributes,"legacy":old,"compactReference":new,"rustParametersPerMessage":write,"profiledFirst100BatchPlan":batch_plan,"remainingPlanBefore":count_before,"remainingPlanAfter":count_after,"actualApplyBatches":batches,"emptyApplyMs":empty_ms,"rewrittenBeforeVacuum":{"heapBytes":rewrite.get::<i64,_>("heap"),"totalBytes":rewrite.get::<i64,_>("total")},"rewrittenAfterOrdinaryVacuum":{"heapBytes":vacuum.get::<i64,_>("heap"),"totalBytes":vacuum.get::<i64,_>("total")}});
    let safe = serde_json::to_string(&receipt)
        .unwrap()
        .replace(&account.to_string(), "SCOPED_ACCOUNT");
    println!("CACHE_BENCHMARK_JSON={safe}");
}
