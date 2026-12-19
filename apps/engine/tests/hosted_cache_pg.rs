//! Requires a fresh, disposable database; never points at the live SDK fixture.
use mail_engine::{
    blob::{BlobStorage, FileBlobs},
    hosted::{
        body_cache::{self, Scope},
        store::{Actor, Kernel},
    },
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use std::{borrow::Cow, env, fs, os::unix::fs::PermissionsExt, process::Command, sync::Arc};
use uuid::Uuid;

async fn rows(pool: &PgPool) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(to_jsonb(e) ORDER BY id),'[]'::jsonb) FROM engine_emails e",
    )
    .fetch_one(pool)
    .await
}
fn cli(
    url_file: &std::path::Path,
    scope_file: &std::path::Path,
    mode: &str,
) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_mail-engine"))
        .args(["hosted-cache", mode, "--scope-file"])
        .arg(scope_file)
        .env("KURRIER_ENGINE_DATABASE_URL_FILE", url_file)
        .env("KURRIER_ENGINE_AUTH_CONFIG", "/missing-auth-not-needed")
        .env(
            "KURRIER_ENGINE_OBJECT_CONFIG",
            "/missing-objects-not-needed",
        )
        .env("KURRIER_ENGINE_SES_CONFIG", "/missing-provider-not-needed")
        .output()
        .expect("synthetic CLI starts")
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires fresh engine_cache_policy_test_* DB via KURRIER_ENGINE_TEST_DATABASE_URL_FILE"]
async fn cache_policy_upgrade_scopes_locks_retries_and_new_writes()
-> Result<(), Box<dyn std::error::Error>> {
    let url = fs::read_to_string(env::var("KURRIER_ENGINE_TEST_DATABASE_URL_FILE")?)?;
    let endpoint = url::Url::parse(url.trim())?;
    assert!(
        matches!(endpoint.host_str(), Some("127.0.0.1" | "localhost"))
            && endpoint.path().starts_with("/engine_cache_policy_test_")
    );
    let pool = PgPool::connect(url.trim()).await?;
    let mut old = sqlx::migrate!();
    old.migrations = Cow::Owned(old.iter().filter(|m| m.version < 8).cloned().collect());
    old.run(&pool).await?;
    let temp = tempfile::tempdir()?;
    let blobs = Arc::new(FileBlobs::new(temp.path().join("blobs"))?);
    let raw = b"Subject: Canonical raw retained\r\n\r\nCanonical body.\r\n".to_vec();
    let hash = format!("{:x}", Sha256::digest(&raw));
    blobs.put(&hash, &raw)?;
    let application = format!("cache-test-{}", Uuid::new_v4());
    let tenant = Uuid::new_v4();
    let principal = Uuid::new_v4();
    sqlx::query("INSERT INTO engine_applications(id) VALUES($1)")
        .bind(&application)
        .execute(&pool)
        .await?;
    sqlx::query("INSERT INTO engine_tenants(id,application,external_key,display_name,active) VALUES($1,$2,'scope','Synthetic',true)").bind(tenant).bind(&application).execute(&pool).await?;
    sqlx::query("INSERT INTO engine_principals(id,application,external_key,auth_issuer,auth_subject,active) VALUES($1,$2,'actor','https://auth.engine.test','cache',true)").bind(principal).bind(&application).execute(&pool).await?;
    sqlx::query("INSERT INTO engine_members(tenant_id,principal_id,application,active) VALUES($1,$2,$3,true)").bind(tenant).bind(principal).bind(&application).execute(&pool).await?;
    let mut scopes = Vec::new();
    let mut folders = Vec::new();
    let mut ids: Vec<Vec<Uuid>> = Vec::new();
    let legacy = json!({"subject":"legacy first","messageId":["parent@example.invalid"],"from":[],"to":[],"preview":"unchanged preview","hasAttachment":true,"unknown":{"bodyValues":"keep nested"},"bodyValues":{"1":{"value":"CACHE_PRIVATE_BODY_NOT_LOGGED","isTruncated":false,"isEncodingProblem":false}},"textBody":[],"htmlBody":[],"attachments":[]});
    for (name, count) in [("a", 6), ("b", 4)] {
        let account = Uuid::new_v4();
        let folder = Uuid::new_v4();
        sqlx::query("INSERT INTO engine_accounts(id,tenant_id,external_key,display_name,active) VALUES($1,$2,$3,$3,true)").bind(account).bind(tenant).bind(name).execute(&pool).await?;
        sqlx::query("INSERT INTO engine_grants(tenant_id,account_id,principal_id,can_read,can_modify) VALUES($1,$2,$3,true,true)").bind(tenant).bind(account).bind(principal).execute(&pool).await?;
        sqlx::query("INSERT INTO engine_folders(id,account_id,name,role,uid_validity,next_uid) VALUES($1,$2,'Inbox','inbox',1,100)").bind(folder).bind(account).execute(&pool).await?;
        let mut members = Vec::new();
        for uid in 1..=count {
            let id = Uuid::new_v4();
            sqlx::query("INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,parsed) VALUES($1,$2,$3,$4,now(),$5,$6)").bind(id).bind(account).bind(&hash).bind(raw.len() as i64).bind(Uuid::new_v4()).bind(&legacy).execute(&pool).await?;
            sqlx::query("INSERT INTO engine_memberships(id,account_id,folder_id,email_id,uid) VALUES($1,$2,$3,$4,$5)").bind(Uuid::new_v4()).bind(account).bind(folder).bind(id).bind(i64::from(uid)).execute(&pool).await?;
            members.push(id);
        }
        scopes.push(Scope {
            application: application.clone(),
            tenant_id: tenant,
            account_id: account,
        });
        folders.push(folder);
        ids.push(members);
    }
    let before = rows(&pool).await?;
    let url_file = temp.path().join("database-url");
    fs::write(&url_file, &url)?;
    fs::set_permissions(&url_file, fs::Permissions::from_mode(0o600))?;
    let scope_file = temp.path().join("scope.json");
    fs::write(&scope_file, serde_json::to_vec(&scopes[0])?)?;
    let old_preview = cli(&url_file, &scope_file, "preview");
    assert!(old_preview.status.success());
    let receipt: Value = serde_json::from_slice(&old_preview.stdout)?;
    assert_eq!(receipt["eligibleRows"], 6);
    assert_eq!(receipt["writeFenceActive"], false);
    assert!(!String::from_utf8_lossy(&old_preview.stderr).contains(&tenant.to_string()));
    let rejected = cli(&url_file, &scope_file, "apply");
    assert!(!rejected.status.success());
    assert!(rejected.stdout.is_empty());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("unsupportedPolicy"));
    assert_eq!(rows(&pool).await?, before);
    let version: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await?;
    assert_eq!(version, 7);
    sqlx::migrate!().run(&pool).await?;
    let upgraded = rows(&pool).await?;
    let projected = upgraded
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            assert_eq!(row["header_cache_format"], 0);
            let mut row = row.clone();
            for key in [
                "header_cache_format",
                "header_operational_facts",
                "sent_at_sort_seconds",
                "sent_at_sort_nanos",
                "reply_parent_context",
                "header_cache_fingerprint",
            ] {
                row.as_object_mut().unwrap().remove(key);
            }
            row
        })
        .collect::<Vec<_>>();
    assert_eq!(json!(projected), before);
    assert_eq!(
        body_cache::preview(&pool, &scopes[0]).await?["writeFenceActive"],
        true
    );
    let kernel = Kernel::connect(
        url.trim(),
        application.clone(),
        blobs.clone(),
        "cache-test-storage".into(),
    )
    .await?;
    let actor = Actor {
        principal,
        tenant,
        subject: "cache".into(),
    };
    let args = json!({"accountId":scopes[0].account_id,"ids":ids[0]});
    let view = kernel.mail_get(&actor, "Email", args.clone()).await?;
    let states: Value = sqlx::query_scalar(
        "SELECT jsonb_agg(jsonb_build_array(id,change_state) ORDER BY id) FROM engine_accounts",
    )
    .fetch_one(&pool)
    .await?;
    let mut lock = pool.begin().await?;
    sqlx::query("SELECT id FROM engine_emails WHERE account_id=$1 FOR UPDATE")
        .bind(scopes[0].account_id)
        .fetch_all(&mut *lock)
        .await?;
    let skipped = body_cache::apply(&pool, &scopes[0], 100).await?;
    assert_eq!(skipped["rowsCompactedThisCall"], 0);
    assert_eq!(skipped["eligibleRowsRemaining"], 6);
    assert_eq!(skipped["outcome"], "more");
    lock.rollback().await?;
    let first = body_cache::apply(&pool, &scopes[0], 2).await?;
    assert_eq!(first["rowsCompactedThisCall"], 2);
    assert_eq!(first["eligibleRowsRemaining"], 4);
    let last = body_cache::apply(&pool, &scopes[0], 100).await?;
    assert_eq!(last["rowsCompactedThisCall"], 4);
    assert_eq!(last["outcome"], "complete");
    assert!(last["jsonbValueBytesAfter"].as_i64() < last["jsonbValueBytesBefore"].as_i64());
    let retry = body_cache::apply(&pool, &scopes[0], 100).await?;
    assert_eq!(retry["rowsCompactedThisCall"], 0);
    assert_eq!(retry["eligibleRowsRemaining"], 0);
    assert_eq!(kernel.mail_get(&actor, "Email", args).await?, view);
    assert_eq!(
        sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_agg(jsonb_build_array(id,change_state) ORDER BY id) FROM engine_accounts"
        )
        .fetch_one(&pool)
        .await?,
        states
    );
    for row in sqlx::query("SELECT parsed FROM engine_emails WHERE account_id=$1")
        .bind(scopes[0].account_id)
        .fetch_all(&pool)
        .await?
    {
        let expected = legacy
            .as_object()
            .unwrap()
            .iter()
            .filter(|(k, _)| {
                !["bodyValues", "textBody", "htmlBody", "attachments"].contains(&k.as_str())
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<serde_json::Map<_, _>>();
        assert_eq!(row.get::<Value, _>("parsed"), Value::Object(expected));
    }
    let mut wrong = scopes[1].clone();
    wrong.tenant_id = Uuid::new_v4();
    assert_eq!(
        body_cache::apply(&pool, &wrong, 100)
            .await
            .unwrap_err()
            .code,
        "invalidScope"
    );
    wrong = scopes[1].clone();
    wrong.application = "another-application".into();
    assert_eq!(
        body_cache::preview(&pool, &wrong).await.unwrap_err().code,
        "invalidScope"
    );
    assert_eq!(
        body_cache::apply(&pool, &scopes[1], 101)
            .await
            .unwrap_err()
            .code,
        "invalidRequest"
    );
    // A failing post-update trigger must roll back every row and hide diagnostics.
    sqlx::raw_sql("CREATE FUNCTION cache_fail_test() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'CACHE_PRIVATE_BODY_NOT_LOGGED'; END $$; CREATE TRIGGER cache_fail_test AFTER UPDATE OF parsed ON engine_emails FOR EACH ROW EXECUTE FUNCTION cache_fail_test();").execute(&pool).await?;
    fs::write(&scope_file, serde_json::to_vec(&scopes[1])?)?;
    let failed = cli(&url_file, &scope_file, "apply");
    assert!(!failed.status.success());
    assert!(failed.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&failed.stderr).contains("CACHE_PRIVATE_BODY_NOT_LOGGED"));
    assert!(!String::from_utf8_lossy(&failed.stderr).contains(url.trim()));
    sqlx::raw_sql(
        "DROP TRIGGER cache_fail_test ON engine_emails; DROP FUNCTION cache_fail_test();",
    )
    .execute(&pool)
    .await?;
    assert_eq!(
        body_cache::preview(&pool, &scopes[1]).await?["eligibleRows"],
        4
    );
    // A table DDL lock cannot turn the bounded apply into an indefinite wait.
    let mut ddl = pool.begin().await?;
    sqlx::query("LOCK TABLE engine_emails IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *ddl)
        .await?;
    let timed = cli(&url_file, &scope_file, "apply");
    assert!(!timed.status.success());
    assert!(timed.stdout.is_empty());
    assert!(String::from_utf8_lossy(&timed.stderr).contains("unavailable"));
    ddl.rollback().await?;
    assert_eq!(
        body_cache::preview(&pool, &scopes[1]).await?["eligibleRows"],
        4
    );
    // Statement timeout rolls back the whole batch, including trigger work.
    sqlx::raw_sql("CREATE FUNCTION cache_slow_test() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(6); RETURN NEW; END $$; CREATE TRIGGER cache_slow_test AFTER UPDATE OF parsed ON engine_emails FOR EACH ROW EXECUTE FUNCTION cache_slow_test();")
        .execute(&pool).await?;
    let timed = cli(&url_file, &scope_file, "apply");
    assert!(!timed.status.success());
    assert!(timed.stdout.is_empty());
    assert!(String::from_utf8_lossy(&timed.stderr).contains("unavailable"));
    sqlx::raw_sql(
        "DROP TRIGGER cache_slow_test ON engine_emails; DROP FUNCTION cache_slow_test();",
    )
    .execute(&pool)
    .await?;
    assert_eq!(
        body_cache::preview(&pool, &scopes[1]).await?["eligibleRows"],
        4
    );
    // Rust insertion omission is independently effective while the DB fence is disabled.
    sqlx::query("ALTER TABLE engine_emails DISABLE TRIGGER engine_emails_omit_body_cache_v1")
        .execute(&pool)
        .await?;
    assert_eq!(
        body_cache::preview(&pool, &scopes[1]).await?["writeFenceActive"],
        false
    );
    assert_eq!(
        body_cache::apply(&pool, &scopes[1], 1)
            .await
            .unwrap_err()
            .code,
        "unsupportedPolicy"
    );
    let copied=kernel.email_copy(&actor,json!({"fromAccountId":scopes[1].account_id,"accountId":scopes[0].account_id,"kurrierClientMutationId":Uuid::new_v4(),"create":{"copy":{"id":ids[1][2],"mailboxIds":{folders[0].to_string():true}}}})).await?;
    let copy = Uuid::parse_str(copied["copy"]["created"]["copy"]["id"].as_str().unwrap())?;
    let upload = kernel
        .upload(&actor, scopes[0].account_id, raw.clone(), "message/rfc822")
        .await?;
    let imported=kernel.mail_import(&actor,json!({"accountId":scopes[0].account_id,"emails":{"new":{"blobId":upload["blobId"],"mailboxIds":{folders[0].to_string():true}}}})).await?;
    let import = Uuid::parse_str(imported["created"]["new"]["id"].as_str().unwrap())?;
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM engine_emails WHERE id=ANY($1) AND parsed ?| ARRAY['bodyValues','textBody','htmlBody','attachments']").bind(vec![copy,import]).fetch_one(&pool).await?;
    assert_eq!(count, 0);
    sqlx::query("ALTER TABLE engine_emails ENABLE TRIGGER engine_emails_omit_body_cache_v1")
        .execute(&pool)
        .await?;
    // Unstamped old writers are rejected; explicit honest legacy-copy stamps
    // retain storage-only omission. NULL/nonobject errors are not repaired.
    let insert = "INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,parsed) VALUES($1,$2,$3,$4,now(),$5,$6)";
    let direct = Uuid::new_v4();
    assert!(
        sqlx::query(sqlx::AssertSqlSafe(insert))
            .bind(direct)
            .bind(scopes[0].account_id)
            .bind(&hash)
            .bind(raw.len() as i64)
            .bind(Uuid::new_v4())
            .bind(&legacy)
            .execute(&pool)
            .await
            .is_err()
    );
    sqlx::query("INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,parsed,header_cache_format,header_operational_facts,header_cache_fingerprint) VALUES($1,$2,$3,$4,now(),$5,$6,1,engine_header_operational_facts_v1($6),engine_header_cache_fingerprint_v2($1,$2,$3,$4,$5,1::smallint,$6,engine_header_operational_facts_v1($6),NULL,NULL,NULL))")
        .bind(direct).bind(scopes[0].account_id).bind(&hash).bind(raw.len() as i64).bind(Uuid::new_v4()).bind(&legacy).execute(&pool).await?;
    assert_eq!(
        body_cache::preview(&pool, &scopes[0]).await?["eligibleRows"],
        0
    );
    for value in [None, Some(Value::Null), Some(json!([]))] {
        let error = sqlx::query(sqlx::AssertSqlSafe(insert))
            .bind(Uuid::new_v4())
            .bind(scopes[0].account_id)
            .bind(&hash)
            .bind(raw.len() as i64)
            .bind(Uuid::new_v4())
            .bind(value)
            .execute(&pool)
            .await
            .unwrap_err();
        assert!(matches!(
            error.as_database_error().and_then(|e| e.code()).as_deref(),
            Some("23502" | "23514")
        ));
    }
    // Locks/deletion cannot yield false completion; the new owning policy
    // independently refuses a source-retarget writer while it waits.
    let stable_args = json!({"accountId":scopes[1].account_id,"ids":[ids[1][2],ids[1][3]]});
    let stable = kernel
        .mail_get(&actor, "Email", stable_args.clone())
        .await?;
    let mut held = pool.begin().await?;
    sqlx::query("SELECT id FROM engine_emails WHERE id=ANY($1) FOR UPDATE")
        .bind(vec![ids[1][0], ids[1][1]])
        .fetch_all(&mut *held)
        .await?;
    let pool1 = pool.clone();
    let gone = ids[1][0];
    let delete = tokio::spawn(async move {
        let mut tx = pool1.begin().await?;
        sqlx::query("DELETE FROM engine_memberships WHERE email_id=$1")
            .bind(gone)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM engine_emails WHERE id=$1")
            .bind(gone)
            .execute(&mut *tx)
            .await?;
        tx.commit().await
    });
    let raw2 = b"Subject: New source\r\n\r\nReplacement source.";
    let hash2 = format!("{:x}", Sha256::digest(raw2));
    blobs.put(&hash2, raw2)?;
    let pool2 = pool.clone();
    let changed = ids[1][1];
    let saved_hash = hash2.clone();
    let replace = tokio::spawn(async move {
        sqlx::query("UPDATE engine_emails SET blob_hash=$2,size=$3,parsed=jsonb_build_object('subject','new source','bodyValues','{}'::jsonb) WHERE id=$1").bind(changed).bind(saved_hash).bind(raw2.len() as i64).execute(&pool2).await
    });
    let partial = body_cache::apply(&pool, &scopes[1], 100).await?;
    assert_eq!(partial["rowsCompactedThisCall"], 2);
    assert_eq!(partial["eligibleRowsRemaining"], 2);
    assert_eq!(partial["outcome"], "more");
    held.rollback().await?;
    delete.await??;
    assert!(replace.await?.is_err());
    assert_eq!(
        body_cache::apply(&pool, &scopes[1], 100).await?["outcome"],
        "complete"
    );
    assert_eq!(kernel.mail_get(&actor, "Email", stable_args).await?, stable);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM engine_emails WHERE id=$1")
            .bind(gone)
            .fetch_one(&pool)
            .await?,
        0
    );
    let source = sqlx::query(
        "SELECT blob_hash,parsed->>'subject' AS subject FROM engine_emails WHERE id=$1",
    )
    .bind(changed)
    .fetch_one(&pool)
    .await?;
    assert_eq!(source.get::<String, _>("blob_hash"), hash);
    assert_eq!(source.get::<String, _>("subject"), "legacy first");
    // A simultaneous flag writer holds one eligible row; no stale JSON or flags are restored.
    sqlx::raw_sql("ALTER TABLE engine_emails DISABLE TRIGGER engine_emails_omit_body_cache_v1")
        .execute(&pool)
        .await?;
    sqlx::query("UPDATE engine_emails SET parsed=$2 WHERE id=ANY($1)")
        .bind(vec![ids[1][2], ids[1][3]])
        .bind(&legacy)
        .execute(&pool)
        .await?;
    sqlx::raw_sql("ALTER TABLE engine_emails ENABLE TRIGGER engine_emails_omit_body_cache_v1")
        .execute(&pool)
        .await?;
    let mut flag_writer = pool.begin().await?;
    sqlx::query("UPDATE engine_emails SET keywords=$2 WHERE id=$1")
        .bind(ids[1][2])
        .bind(json!({"$seen":true}))
        .execute(&mut *flag_writer)
        .await?;
    let partial = body_cache::apply(&pool, &scopes[1], 100).await?;
    assert_eq!(partial["rowsCompactedThisCall"], 1);
    assert_eq!(partial["eligibleRowsRemaining"], 1);
    flag_writer.commit().await?;
    assert_eq!(
        body_cache::apply(&pool, &scopes[1], 100).await?["outcome"],
        "complete"
    );
    assert_eq!(
        sqlx::query_scalar::<_, Value>("SELECT keywords FROM engine_emails WHERE id=$1")
            .bind(ids[1][2])
            .fetch_one(&pool)
            .await?,
        json!({"$seen":true})
    );
    // Re-seed legacy payloads only inside this disposable database, then race callers.
    sqlx::raw_sql("ALTER TABLE engine_emails DISABLE TRIGGER engine_emails_omit_body_cache_v1")
        .execute(&pool)
        .await?;
    sqlx::query("UPDATE engine_emails SET parsed=$2 WHERE id=ANY($1)")
        .bind(vec![ids[1][2], ids[1][3]])
        .bind(&legacy)
        .execute(&pool)
        .await?;
    sqlx::raw_sql("ALTER TABLE engine_emails ENABLE TRIGGER engine_emails_omit_body_cache_v1")
        .execute(&pool)
        .await?;
    let (a, b) = tokio::join!(
        body_cache::apply(&pool, &scopes[1], 1),
        body_cache::apply(&pool, &scopes[1], 1)
    );
    assert_eq!(
        a?["rowsCompactedThisCall"].as_i64().unwrap()
            + b?["rowsCompactedThisCall"].as_i64().unwrap(),
        2
    );
    assert_eq!(
        body_cache::preview(&pool, &scopes[1]).await?["eligibleRows"],
        0
    );
    let succeeded = cli(&url_file, &scope_file, "apply");
    assert!(succeeded.status.success());
    let receipt: Value = serde_json::from_slice(&succeeded.stdout)?;
    assert_eq!(receipt["outcome"], "complete");
    assert_eq!(receipt["rowsCompactedThisCall"], 0);
    let event: Value = serde_json::from_slice(&succeeded.stderr)?;
    assert_eq!(event["fields"]["outcome"], "succeeded");
    assert!(!String::from_utf8_lossy(&succeeded.stderr).contains(&tenant.to_string()));
    Ok(())
}
