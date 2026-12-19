//! Disposable migration/operator/old-writer probes; no network mail or live scopes.
use mail_engine::object::{ObjectFuture, ObjectLease, ObjectStore};
use mail_engine::{
    blob::{BlobStorage, FileBlobs},
    hosted::{
        body_cache::Scope,
        header_cache_operator as cache,
        store::{Actor, Kernel},
    },
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use std::sync::{
    Condvar, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
struct WireProxy {
    bytes: Arc<AtomicU64>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for WireProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl WireProxy {
    async fn connect(original: &url::Url) -> Result<(Self, PgPool), Box<dyn std::error::Error>> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let bytes = Arc::new(AtomicU64::new(0));
        let observed = bytes.clone();
        let host = original.host_str().unwrap().to_owned();
        let upstream = original.port().unwrap_or(5432);
        let task = tokio::spawn(async move {
            let mut connections = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    accepted=listener.accept()=>{
                        let Ok((client,_))=accepted else{break};let host=host.clone();let bytes=observed.clone();
                        connections.spawn(async move{
                            let server=tokio::net::TcpStream::connect((host.as_str(),upstream)).await?;
                            let (mut cr,mut cw)=client.into_split();let (mut sr,mut sw)=server.into_split();
                            let upload=async{tokio::io::copy(&mut cr,&mut sw).await?;sw.shutdown().await};
                            let download=async{let mut buffer=[0u8;16384];loop{let n=sr.read(&mut buffer).await?;if n==0{break}bytes.fetch_add(n as u64,Ordering::SeqCst);cw.write_all(&buffer[..n]).await?;}cw.shutdown().await};
                            tokio::try_join!(upload,download)?;Ok::<_,std::io::Error>(())
                        });
                    }
                    _=connections.join_next(),if !connections.is_empty()=>{}
                }
            }
        });
        let mut proxied = original.clone();
        proxied.set_host(Some("127.0.0.1"))?;
        proxied.set_port(Some(port)).map_err(|_| "proxy port")?;
        let pool = PgPool::connect(proxied.as_str()).await?;
        Ok((Self { bytes, task }, pool))
    }
}
use std::{
    borrow::Cow,
    env, fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
    sync::Arc,
};
use uuid::Uuid;
struct Gate {
    entered: AtomicBool,
    released: Mutex<bool>,
    wake: Condvar,
    slots: Mutex<Option<Arc<tokio::sync::Semaphore>>>,
}
impl Gate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            entered: AtomicBool::new(false),
            released: Mutex::new(false),
            wake: Condvar::new(),
            slots: Mutex::new(None),
        })
    }
    fn wait(&self, lease: &ObjectLease) {
        *self.slots.lock().unwrap() = Some(lease.semaphore().clone());
        self.entered.store(true, Ordering::SeqCst);
        let mut done = self.released.lock().unwrap();
        while !*done {
            done = self.wake.wait(done).unwrap();
        }
    }
    async fn entered(&self) {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while !self.entered.load(Ordering::SeqCst) {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    }
    fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.wake.notify_all();
    }
}
struct Release(Arc<Gate>);
impl Drop for Release {
    fn drop(&mut self) {
        self.0.release();
    }
}
struct GateObjects {
    inner: Arc<FileBlobs>,
    gate: Arc<Gate>,
    on_put: bool,
}
impl ObjectStore for GateObjects {
    fn load<'a>(&'a self, hash: &'a str, lease: ObjectLease) -> ObjectFuture<'a, Option<Vec<u8>>> {
        let hash = hash.to_owned();
        let inner = self.inner.clone();
        let gate = self.gate.clone();
        let wait = !self.on_put;
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                if wait {
                    gate.wait(&lease);
                }
                let _lease = lease;
                inner.load(&hash)
            })
            .await?
        })
    }
    fn put<'a>(
        &'a self,
        hash: &'a str,
        bytes: Vec<u8>,
        lease: ObjectLease,
    ) -> ObjectFuture<'a, ()> {
        let hash = hash.to_owned();
        let inner = self.inner.clone();
        let gate = self.gate.clone();
        let wait = self.on_put;
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                if wait {
                    gate.wait(&lease);
                }
                let _lease = lease;
                inner.put(&hash, &bytes)
            })
            .await?
        })
    }
}
fn cli(root: &Path, mode: &str) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mail-engine"));
    command
        .args(["hosted-header-cache", mode, "--scope-file"])
        .arg(root.join("scope.json"))
        .env(
            "KURRIER_ENGINE_DATABASE_URL_FILE",
            root.join("database-url"),
        )
        .env("MAIL_ENGINE_DATA", root)
        .env("MAIL_ENGINE_BLOB_BACKEND", "filesystem")
        .env("KURRIER_ENGINE_AUTH_CONFIG", "/missing-unused-auth")
        .env("KURRIER_ENGINE_SES_CONFIG", "/missing-unused-provider");
    if mode == "preview" {
        command.env("KURRIER_ENGINE_OBJECT_CONFIG", "/missing-unused-objects");
    } else {
        command.env_remove("KURRIER_ENGINE_OBJECT_CONFIG");
    }
    command.output().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires new engine_header_cache_test_* DB in KURRIER_ENGINE_TEST_DATABASE_URL_FILE; no AWS"]
async fn migration_projection_fences_hot_flags_and_bounded_reconstruction()
-> Result<(), Box<dyn std::error::Error>> {
    let url = fs::read_to_string(env::var("KURRIER_ENGINE_TEST_DATABASE_URL_FILE")?)?;
    let address = url::Url::parse(url.trim())?;
    assert!(
        matches!(address.host_str(), Some("localhost" | "127.0.0.1"))
            && address.path().starts_with("/engine_header_cache_test_")
    );
    let pool = PgPool::connect(url.trim()).await?;
    let mut old = sqlx::migrate!();
    old.migrations = Cow::Owned(old.iter().filter(|m| m.version <= 8).cloned().collect());
    old.run(&pool).await?;
    let temp = tempfile::tempdir()?;
    let blobs = Arc::new(FileBlobs::new(temp.path().join("blobs"))?);
    let app = format!("headers-{}", Uuid::new_v4());
    let tenant = Uuid::new_v4();
    let account = Uuid::new_v4();
    let principal = Uuid::new_v4();
    let folder = Uuid::new_v4();
    sqlx::query("INSERT INTO engine_applications(id) VALUES($1)")
        .bind(&app)
        .execute(&pool)
        .await?;
    sqlx::query("INSERT INTO engine_tenants(id,application,external_key,display_name,active) VALUES($1,$2,'t','Synthetic',true)").bind(tenant).bind(&app).execute(&pool).await?;
    sqlx::query("INSERT INTO engine_accounts(id,tenant_id,external_key,display_name,active) VALUES($1,$2,'a','Synthetic',true)").bind(account).bind(tenant).execute(&pool).await?;
    sqlx::query("INSERT INTO engine_principals(id,application,external_key,auth_issuer,auth_subject,active) VALUES($1,$2,'p','urn:test','p',true)").bind(principal).bind(&app).execute(&pool).await?;
    sqlx::query("INSERT INTO engine_members(tenant_id,principal_id,application,active) VALUES($1,$2,$3,true)").bind(tenant).bind(principal).bind(&app).execute(&pool).await?;
    sqlx::query("INSERT INTO engine_grants(tenant_id,account_id,principal_id,can_read,can_modify) VALUES($1,$2,$3,true,true)").bind(tenant).bind(account).bind(principal).execute(&pool).await?;
    sqlx::query("INSERT INTO engine_folders(id,account_id,name,role,uid_validity,next_uid) VALUES($1,$2,'Inbox','inbox',1,10)").bind(folder).bind(account).execute(&pool).await?;
    let raw=b"Subject: first\r\nSubject: =?UTF-8?Q?caf=C3=A9?=\r\nMessage-ID: <one@example.invalid>\r\nMessage-ID: <last@example.invalid>\r\nDate: Sat, 31 Dec 2016 23:59:60 +0000\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG";
    let second = b"Subject: Second unique object\r\n\r\nBody";
    let legacy = json!({"subject":"first","messageId":["one@example.invalid"],"from":[],"to":[],"preview":"keep preview","hasAttachment":false,"unknown":{"keep":"value"}});
    let mut ids = Vec::new();
    for index in 1..=4u128 {
        let bytes = if index <= 3 {
            raw.as_slice()
        } else {
            second.as_slice()
        };
        let hash = format!("{:x}", Sha256::digest(bytes));
        blobs.put(&hash, bytes)?;
        let id = Uuid::from_u128(index);
        ids.push(id);
        sqlx::query("INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,parsed) VALUES($1,$2,$3,$4,now(),$5,$6)").bind(id).bind(account).bind(hash).bind(bytes.len() as i64).bind(Uuid::new_v4()).bind(&legacy).execute(&pool).await?;
        sqlx::query("INSERT INTO engine_memberships(id,account_id,folder_id,email_id,uid) VALUES($1,$2,$3,$4,$5)").bind(Uuid::new_v4()).bind(account).bind(folder).bind(id).bind(index as i64).execute(&pool).await?;
    }
    let scope = Scope {
        application: app.clone(),
        tenant_id: tenant,
        account_id: account,
    };
    for (name, bytes) in [
        ("database-url", url.as_bytes().to_vec()),
        ("scope.json", serde_json::to_vec(&scope)?),
    ] {
        let path = temp.path().join(name);
        fs::write(&path, bytes)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    }
    let initial_cli = cli(temp.path(), "preview");
    assert!(initial_cli.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&initial_cli.stdout)?["rowsByFormat"]["legacy0"],
        4
    );
    let rejected = cli(temp.path(), "apply");
    assert!(!rejected.status.success());
    assert!(rejected.stdout.is_empty());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT max(version) FROM _sqlx_migrations")
            .fetch_one(&pool)
            .await?,
        8
    );
    let before: Value =
        sqlx::query_scalar("SELECT jsonb_agg(to_jsonb(e) ORDER BY id) FROM engine_emails e")
            .fetch_one(&pool)
            .await?;
    assert_eq!(
        cache::preview(&pool, &scope).await?["rowsByFormat"]["legacy0"],
        4
    );
    let identity = format!(
        "filesystem-v2:{:x}",
        Sha256::digest(
            fs::canonicalize(temp.path().join("blobs"))?
                .as_os_str()
                .as_encoded_bytes()
        )
    );
    let kernel = Kernel::connect(url.trim(), app, blobs.clone(), identity).await?;
    let after:Value=sqlx::query_scalar("SELECT jsonb_agg(to_jsonb(e)-ARRAY['header_cache_format','header_operational_facts','sent_at_sort_seconds','sent_at_sort_nanos','reply_parent_context','header_cache_fingerprint'] ORDER BY id) FROM engine_emails e").fetch_one(&pool).await?;
    assert_eq!(before, after);
    assert_eq!(
        cache::preview(&pool, &scope).await?["writeFenceActive"],
        true
    );
    let first = cache::apply(&pool, &scope, kernel.blobs.clone(), 10, None)
        .await
        .unwrap();
    assert_eq!(first["committedRows"], 3);
    assert_eq!(first["viewChangedRows"], 3);
    assert_eq!(first["rawLoadsAttempted"], 1);
    assert_eq!(first["stopReason"], "sourceBudget");
    assert_eq!(first["remainingRows"], 1);
    assert_eq!(first["lastAttempted"], ids[2].to_string());
    let repaired = sqlx::query("SELECT * FROM engine_emails WHERE id=$1")
        .bind(ids[0])
        .fetch_one(&pool)
        .await?;
    let parsed: Value = repaired.get("parsed");
    assert_eq!(parsed["subject"], "café");
    assert_eq!(parsed["messageId"][0], "last@example.invalid");
    assert_eq!(parsed["unknown"], legacy["unknown"]);
    assert_eq!(parsed["preview"], legacy["preview"]);
    assert_eq!(repaired.get::<i32, _>("sent_at_sort_nanos"), 1_000_000_000);
    let facts: Value = repaired.get("header_operational_facts");
    assert_eq!(facts["draftMessageId"], "one@example.invalid");
    assert_eq!(
        sqlx::query_scalar::<_, Value>("SELECT engine_header_operational_facts_v1($1)")
            .bind(&legacy)
            .fetch_one(&pool)
            .await?,
        facts
    );
    let changes: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT object_type FROM engine_changes")
            .fetch_all(&pool)
            .await?;
    assert_eq!(changes, vec!["Email"]);
    // A large, deliberately low-compressibility unknown field stays untouched.
    // Replace the ACTUAL new guard briefly: a flag-only update must not call it.
    sqlx::query("UPDATE engine_emails SET parsed=parsed||jsonb_build_object('largeUnknown',(SELECT string_agg(md5(g::text),'') FROM generate_series(1,20000) g)) WHERE id=$1").bind(ids[0]).execute(&pool).await?;
    let stored: i32 =
        sqlx::query_scalar("SELECT pg_column_size(parsed) FROM engine_emails WHERE id=$1")
            .bind(ids[0])
            .fetch_one(&pool)
            .await?;
    assert!(stored > 100000);
    sqlx::raw_sql("CREATE OR REPLACE FUNCTION engine_header_cache_guard_v2() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'should not run'; END $$;").execute(&pool).await?;
    sqlx::query(
        "UPDATE engine_emails SET keywords=jsonb_build_object('$seen',true) WHERE account_id=$1",
    )
    .bind(account)
    .execute(&pool)
    .await?;
    let migration = include_str!("../migrations/0009_canonical_header_cache.sql");
    let original = migration
        .split("CREATE FUNCTION engine_header_cache_guard_v2()")
        .nth(1)
        .unwrap()
        .split("CREATE TRIGGER")
        .next()
        .unwrap();
    let restore = format!("CREATE OR REPLACE FUNCTION engine_header_cache_guard_v2(){original}");
    sqlx::raw_sql(sqlx::AssertSqlSafe(restore.as_str()))
        .execute(&pool)
        .await?;
    assert_eq!(
        cache::preview(&pool, &scope).await?["writeFenceActive"],
        true
    );
    assert!(sqlx::query("UPDATE engine_emails SET parsed=jsonb_set(parsed,'{subject}','\"stale\"'::jsonb) WHERE id=$1").bind(ids[0]).execute(&pool).await.is_err());
    assert!(sqlx::query("UPDATE engine_emails SET header_operational_facts=jsonb_set(header_operational_facts,'{draftMessageId}','null'::jsonb),header_cache_fingerprint=engine_header_cache_fingerprint_v2(id,account_id,blob_hash,size,thread_id,header_cache_format,parsed,jsonb_set(header_operational_facts,'{draftMessageId}','null'::jsonb),sent_at_sort_seconds,sent_at_sort_nanos,reply_parent_context) WHERE id=$1").bind(ids[0]).execute(&pool).await.is_err());
    let last = cache::apply(&pool, &scope, kernel.blobs.clone(), 10, Some(ids[2]))
        .await
        .unwrap();
    assert_eq!(last["outcome"], "complete");
    assert_eq!(last["committedRows"], 1);
    assert_eq!(
        cache::apply(&pool, &scope, kernel.blobs.clone(), 10, None)
            .await
            .unwrap()["committedRows"],
        0
    );
    let actor = Actor {
        tenant,
        principal,
        subject: "p".into(),
    };
    let summary = kernel
        .mail_get(
            &actor,
            "Email",
            json!({"accountId":account,"ids":[ids[0]],"properties":["id","subject","messageId"]}),
        )
        .await?;
    assert_eq!(summary["list"][0]["subject"], "café");
    assert_eq!(kernel.mail_get(&actor,"Email",json!({"accountId":account,"ids":[ids[0]],"properties":["bodyValues"],"fetchAllBodyValues":true})).await.unwrap_err().code,"invalidData");
    // SQL validator parity includes literal @ and filter-before-limit behavior.
    for (id, valid) in [
        ("a@[x@y]", true),
        ("a@[x\\y]", false),
        ("a..b@x", false),
        ("a.b+tag@example.invalid", true),
    ] {
        assert_eq!(
            sqlx::query_scalar::<_, bool>("SELECT engine_operational_message_id_v1($1)")
                .bind(id)
                .fetch_one(&pool)
                .await?,
            valid
        );
    }
    let array = (0..120)
        .map(|i| {
            if i < 10 {
                json!("invalid")
            } else {
                json!(format!("{i}@example.invalid"))
            }
        })
        .collect::<Vec<_>>();
    let ordered: Value = sqlx::query_scalar("SELECT engine_header_operational_facts_v1($1)")
        .bind(json!({"messageId":array}))
        .fetch_one(&pool)
        .await?;
    assert_eq!(
        ordered["orderedMessageHashes"].as_array().unwrap().len(),
        100
    );
    assert!(ordered["draftMessageId"].is_null());
    // Negative epochs use normalized modulo for leap-second position. The DB
    // checks the tuple shape; the canonical Rust codec owns Date decoding.
    for (seconds, allowed) in [(-1i64, true), (-2, false), (-61, true), (-60, false)] {
        let id = Uuid::new_v4();
        let result=sqlx::query("INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,parsed,header_cache_format,header_operational_facts,sent_at_sort_seconds,sent_at_sort_nanos,header_cache_fingerprint) SELECT $1,account_id,blob_hash,size,received_at,$1,parsed,2,header_operational_facts,$3,1000000000,engine_header_cache_fingerprint_v2($1,account_id,blob_hash,size,$1,2::smallint,parsed,header_operational_facts,$3,1000000000,NULL) FROM engine_emails WHERE id=$2").bind(id).bind(ids[0]).bind(seconds).execute(&pool).await;
        assert_eq!(result.is_ok(), allowed);
    }
    // A later failure does not erase the first acknowledged row commit.
    for i in 100..=102u128 {
        let id = Uuid::from_u128(i);
        sqlx::query("INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,parsed,header_cache_format,header_operational_facts,header_cache_fingerprint) SELECT $1,account_id,blob_hash,size,received_at,$1,$3,1,$4,engine_header_cache_fingerprint_v2($1,account_id,blob_hash,size,$1,1::smallint,$3,$4,NULL,NULL,NULL) FROM engine_emails WHERE id=$2").bind(id).bind(ids[0]).bind(&legacy).bind(&facts).execute(&pool).await?;
    }
    sqlx::raw_sql("CREATE FUNCTION header_test_later_failure() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.id='00000000-0000-0000-0000-000000000065'::uuid THEN RAISE EXCEPTION 'private synthetic failure'; END IF; RETURN NEW; END $$; CREATE TRIGGER header_test_later_failure AFTER UPDATE OF header_cache_format ON engine_emails FOR EACH ROW EXECUTE FUNCTION header_test_later_failure();").execute(&pool).await?;
    let failed = cli(temp.path(), "apply");
    assert!(!failed.status.success());
    let stderr = String::from_utf8_lossy(&failed.stderr);
    assert!(stderr.contains("unavailable"));
    assert!(!stderr.contains("private synthetic failure"));
    assert!(!stderr.contains(&tenant.to_string()));
    let receipt: Value = serde_json::from_slice(&failed.stdout)?;
    assert_eq!(receipt["outcome"], "error");
    assert_eq!(receipt["committedRows"], 1);
    assert_eq!(receipt["attemptedRows"], 2);
    assert_eq!(receipt["remainingRows"], 2);
    assert_eq!(receipt["nextAfter"], Uuid::from_u128(100).to_string());
    assert_eq!(receipt["errorCode"], "unavailable");
    sqlx::raw_sql("DROP TRIGGER header_test_later_failure ON engine_emails; DROP FUNCTION header_test_later_failure();").execute(&pool).await?;
    assert_eq!(
        cache::apply(
            &pool,
            &scope,
            kernel.blobs.clone(),
            10,
            Some(Uuid::from_u128(100))
        )
        .await
        .unwrap()["outcome"],
        "complete"
    );
    // Equal wire fields can still repair a previously null effective sort key.
    // An equal UTC tuple is a pure stamp and must not invent an Email event.
    for (wire, header, events) in [
        (
            "1970-01-01T01:00:00+01:00",
            "Thu, 1 Jan 1970 01:00:00 +0100",
            1,
        ),
        ("1970-01-01T00:00:00Z", "Thu, 1 Jan 1970 00:00:00 +0000", 0),
    ] {
        let id = Uuid::new_v4();
        let raw = format!("Date: {header}\r\n\r\n").into_bytes();
        let hash = format!("{:x}", Sha256::digest(&raw));
        blobs.put(&hash, &raw)?;
        let parsed = json!({"subject":null,"from":null,"to":null,"cc":null,"bcc":null,"replyTo":null,"sender":null,"messageId":null,"inReplyTo":null,"references":null,"sentAt":wire,"preview":"","hasAttachment":false});
        sqlx::query("INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,parsed,header_cache_format,header_operational_facts,header_cache_fingerprint) VALUES($1,$2,$3,$4,now(),$1,$5,1,engine_header_operational_facts_v1($5),engine_header_cache_fingerprint_v2($1,$2,$3,$4,$1,1::smallint,$5,engine_header_operational_facts_v1($5),NULL,NULL,NULL))").bind(id).bind(account).bind(hash).bind(raw.len() as i64).bind(&parsed).execute(&pool).await?;
        let before: i64 =
            sqlx::query_scalar("SELECT change_state FROM engine_accounts WHERE id=$1")
                .bind(account)
                .fetch_one(&pool)
                .await?;
        let result = cache::apply(&pool, &scope, kernel.blobs.clone(), 10, None)
            .await
            .unwrap();
        assert_eq!(result["viewChangedRows"], events);
        assert_eq!(result["committedRows"], 1);
        assert_eq!(
            sqlx::query_scalar::<_, Value>("SELECT parsed FROM engine_emails WHERE id=$1")
                .bind(id)
                .fetch_one(&pool)
                .await?,
            parsed
        );
        let after: i64 = sqlx::query_scalar("SELECT change_state FROM engine_accounts WHERE id=$1")
            .bind(account)
            .fetch_one(&pool)
            .await?;
        assert_eq!(after - before, events);
    }
    // Oversized historical JSON is not transferred into Rust or counted as an
    // attempted source. The UUID cursor must remain before this budget item.
    let oversized = Uuid::new_v4();
    sqlx::query("INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,parsed,header_cache_format,header_operational_facts,header_cache_fingerprint) SELECT $1,account_id,blob_hash,size,received_at,$1,$3||jsonb_build_object('oversizedUnknown',repeat('x',67108865)),1,$4,engine_header_cache_fingerprint_v2($1,account_id,blob_hash,size,$1,1::smallint,$3||jsonb_build_object('oversizedUnknown',repeat('x',67108865)),$4,NULL,NULL,NULL) FROM engine_emails WHERE id=$2").bind(oversized).bind(ids[0]).bind(&legacy).bind(&facts).execute(&pool).await?;
    let budgeted = cache::apply(&pool, &scope, kernel.blobs.clone(), 10, None)
        .await
        .unwrap();
    assert_eq!(budgeted["stopReason"], "workBudget");
    assert_eq!(budgeted["attemptedRows"], 0);
    assert_eq!(budgeted["rawLoadsAttempted"], 0);
    assert!(budgeted["lastAttempted"].is_null());
    assert!(budgeted["nextAfter"].is_null());
    assert_eq!(budgeted["remainingRows"], 1);
    sqlx::query("DELETE FROM engine_emails WHERE id=$1")
        .bind(oversized)
        .execute(&pool)
        .await?;
    // A concurrent enlargement after the charged snapshot must stay in PG.
    // Count opaque downstream bytes through a test-only loopback relay: this
    // catches an uncharged second full-JSON read, without inspecting/logging it.
    let enlarged = Uuid::from_u128(199);
    sqlx::query("INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,parsed,header_cache_format,header_operational_facts,header_cache_fingerprint) SELECT $1,account_id,blob_hash,size,received_at,$1,$3,1,$4,engine_header_cache_fingerprint_v2($1,account_id,blob_hash,size,$1,1::smallint,$3,$4,NULL,NULL,NULL) FROM engine_emails WHERE id=$2").bind(enlarged).bind(ids[0]).bind(&legacy).bind(&facts).execute(&pool).await?;
    let (wire, proxied) = WireProxy::connect(&address).await?;
    let gate = Gate::new();
    let release = Release(gate.clone());
    let store = Arc::new(GateObjects {
        inner: blobs.clone(),
        gate: gate.clone(),
        on_put: false,
    });
    let scoped = scope.clone();
    let db = proxied.clone();
    let task = tokio::spawn(async move { cache::apply(&db, &scoped, store, 10, None).await });
    gate.entered().await;
    let before_wire = wire.bytes.load(Ordering::SeqCst);
    sqlx::query("UPDATE engine_emails SET parsed=parsed||jsonb_build_object('concurrentUnknown',repeat('x',67108865)) WHERE id=$1").bind(enlarged).execute(&pool).await?;
    drop(release);
    let result = task.await?.unwrap();
    let transferred = wire.bytes.load(Ordering::SeqCst) - before_wire;
    assert!(
        transferred < 1024 * 1024,
        "final CAS must not transfer the enlarged JSON: {transferred} bytes"
    );
    assert_eq!(result["skipped"]["changed"], 1);
    assert_eq!(result["committedRows"], 0);
    assert_eq!(result["remainingRows"], 1);
    assert!(result["workBytes"].as_u64().unwrap() < 1024 * 1024);
    assert!(
        sqlx::query_scalar::<_, i32>(
            "SELECT octet_length(jsonb_send(parsed)) FROM engine_emails WHERE id=$1"
        )
        .bind(enlarged)
        .fetch_one(&pool)
        .await?
            > 67108864
    );
    proxied.close().await;
    drop(wire);
    sqlx::query("DELETE FROM engine_emails WHERE id=$1")
        .bind(enlarged)
        .execute(&pool)
        .await?;
    // Resume after a source deletion without resurrecting it, and retain a
    // blocking object job's capacity lease after caller cancellation.
    for (i, cancel) in [(200u128, false), (201, true)] {
        let id = Uuid::from_u128(i);
        sqlx::query("INSERT INTO engine_emails(id,account_id,blob_hash,size,received_at,thread_id,parsed,header_cache_format,header_operational_facts,header_cache_fingerprint) SELECT $1,account_id,blob_hash,size,received_at,$1,$3,1,$4,engine_header_cache_fingerprint_v2($1,account_id,blob_hash,size,$1,1::smallint,$3,$4,NULL,NULL,NULL) FROM engine_emails WHERE id=$2").bind(id).bind(ids[0]).bind(&legacy).bind(&facts).execute(&pool).await?;
        let gate = Gate::new();
        let release = Release(gate.clone());
        let store = Arc::new(GateObjects {
            inner: blobs.clone(),
            gate: gate.clone(),
            on_put: false,
        });
        let scoped = scope.clone();
        let db = pool.clone();
        let task = tokio::spawn(async move { cache::apply(&db, &scoped, store, 10, None).await });
        gate.entered().await;
        let slots = gate.slots.lock().unwrap().as_ref().unwrap().clone();
        assert_eq!(slots.available_permits(), 3);
        if cancel {
            task.abort();
            assert!(task.await.unwrap_err().is_cancelled());
            assert_eq!(slots.available_permits(), 3);
            drop(release);
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                while slots.available_permits() != 4 {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
            })
            .await?;
            assert_eq!(
                sqlx::query_scalar::<_, i16>(
                    "SELECT header_cache_format FROM engine_emails WHERE id=$1"
                )
                .bind(id)
                .fetch_one(&pool)
                .await?,
                1
            );
            sqlx::query("DELETE FROM engine_emails WHERE id=$1")
                .bind(id)
                .execute(&pool)
                .await?;
        } else {
            sqlx::query("DELETE FROM engine_emails WHERE id=$1")
                .bind(id)
                .execute(&pool)
                .await?;
            drop(release);
            let receipt = task.await?.unwrap();
            assert_eq!(receipt["skipped"]["changed"], 1);
            assert_eq!(receipt["committedRows"], 0);
            assert_eq!(receipt["remainingRows"], 0);
        }
    }
    // Parent validation is repeated after MIME publication, with account rights
    // unchanged. A deleted parent rejects only this new draft, never resurrects.
    let drafts = Uuid::new_v4();
    let sender = Uuid::new_v4();
    sqlx::query("INSERT INTO engine_folders(id,account_id,name,role,uid_validity,next_uid) VALUES($1,$2,'Drafts','drafts',2,1)").bind(drafts).bind(account).execute(&pool).await?;
    sqlx::query("INSERT INTO engine_addresses(id,tenant_id,account_id,external_key,email,active) VALUES($1,$2,$3,'sender','sender@example.invalid',true)").bind(sender).bind(tenant).bind(account).execute(&pool).await?;
    sqlx::query("INSERT INTO engine_send_as(tenant_id,account_id,address_id,principal_id) VALUES($1,$2,$3,$4)").bind(tenant).bind(account).bind(sender).bind(principal).execute(&pool).await?;
    let gate = Gate::new();
    let release = Release(gate.clone());
    let mut gated = kernel.clone();
    gated.blobs = Arc::new(GateObjects {
        inner: blobs.clone(),
        gate: gate.clone(),
        on_put: true,
    });
    let request = json!({"accountId":account,"kurrierClientMutationId":Uuid::new_v4(),"create":{"draft":{"from":[{"email":"sender@example.invalid"}],"subject":"Re: café","inReplyTo":["last@example.invalid"],"references":["last@example.invalid"],"textBody":[{"partId":"text","type":"text/plain"}],"bodyValues":{"text":{"value":"Body"}},"mailboxIds":{drafts.to_string():true},"keywords":{"$draft":true},"kurrierReplyContext":{"parentEmailId":ids[0]}}}});
    let delegated = Actor {
        tenant,
        principal,
        subject: "p".into(),
    };
    let task = tokio::spawn(async move { gated.email_set(&delegated, request).await });
    gate.entered().await;
    kernel
        .email_set(&actor, json!({"accountId":account,"destroy":[ids[0]]}))
        .await?;
    drop(release);
    let result = task.await??;
    assert_eq!(result["notCreated"]["draft"]["type"], "invalidReplyContext");
    assert_eq!(result["created"], json!({}));
    pool.close().await;
    kernel.pool.close().await;
    Ok(())
}
