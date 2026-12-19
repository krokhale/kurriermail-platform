//! Run-owned PostgreSQL/object probes for all-read races; no provider or live data.
use mail_engine::{
    blob::FileBlobs,
    hosted::store::{Actor, Kernel},
    object::{ObjectFuture, ObjectLease, ObjectStore},
};
use serde_json::{Value, json};
use std::{
    env, fs,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use tokio::sync::{Notify, Semaphore};
use uuid::Uuid;

struct Gated {
    inner: Arc<dyn ObjectStore>,
    entered: Notify,
    released: Semaphore,
    loads: AtomicUsize,
}
impl Gated {
    fn new(inner: Arc<dyn ObjectStore>) -> Arc<Self> {
        Arc::new(Self {
            inner,
            entered: Notify::new(),
            released: Semaphore::new(0),
            loads: AtomicUsize::new(0),
        })
    }
    async fn wait(&self) {
        tokio::time::timeout(std::time::Duration::from_secs(5), self.entered.notified())
            .await
            .unwrap();
    }
}
impl ObjectStore for Gated {
    fn load<'a>(&'a self, hash: &'a str, lease: ObjectLease) -> ObjectFuture<'a, Option<Vec<u8>>> {
        Box::pin(async move {
            self.loads.fetch_add(1, Ordering::SeqCst);
            self.entered.notify_one();
            self.released.acquire().await?.forget();
            self.inner.load(hash, lease).await
        })
    }
    fn put<'a>(
        &'a self,
        hash: &'a str,
        bytes: Vec<u8>,
        lease: ObjectLease,
    ) -> ObjectFuture<'a, ()> {
        self.inner.put(hash, bytes, lease)
    }
}
struct FailedObjects(bool);
impl ObjectStore for FailedObjects {
    fn load<'a>(&'a self, _: &'a str, _: ObjectLease) -> ObjectFuture<'a, Option<Vec<u8>>> {
        Box::pin(async move {
            if self.0 {
                Err(anyhow::anyhow!("synthetic integrity failure"))
            } else {
                Ok(None)
            }
        })
    }
    fn put<'a>(&'a self, _: &'a str, _: Vec<u8>, _: ObjectLease) -> ObjectFuture<'a, ()> {
        Box::pin(async { Err(anyhow::anyhow!("unexpected write")) })
    }
}
async fn imported(
    kernel: &Kernel,
    actor: &Actor,
    account: Uuid,
    folder: Uuid,
    raw: &[u8],
) -> Result<Value, Box<dyn std::error::Error>> {
    let upload = kernel
        .upload(actor, account, raw.to_vec(), "message/rfc822")
        .await?;
    let result=kernel.mail_import(actor,json!({"accountId":account,"emails":{"source":{"blobId":upload["blobId"],"mailboxIds":{folder.to_string():true}}}})).await?;
    Ok(result["created"]["source"].clone())
}

#[tokio::test]
#[ignore = "requires disposable engine_get_test_* loopback PostgreSQL"]
async fn all_read_preserves_initial_state_and_rechecks_sources_access_and_storage()
-> Result<(), Box<dyn std::error::Error>> {
    let url = fs::read_to_string(env::var("KURRIER_ENGINE_TEST_DATABASE_URL_FILE")?)?;
    let parsed = url::Url::parse(url.trim())?;
    assert!(
        matches!(parsed.host_str(), Some("localhost" | "127.0.0.1"))
            && parsed.path().starts_with("/engine_get_test_")
    );
    let temp = tempfile::tempdir()?;
    let application = format!("get-{}", Uuid::new_v4());
    let kernel = Kernel::connect(
        url.trim(),
        application.clone(),
        Arc::new(FileBlobs::new(temp.path().join("blobs"))?),
        format!("get-{}", Uuid::new_v4()),
    )
    .await?;
    let pool = &kernel.pool;
    let tenant = Uuid::new_v4();
    let account = Uuid::new_v4();
    let principal = Uuid::new_v4();
    let folder = Uuid::new_v4();
    sqlx::query("INSERT INTO engine_tenants(id,application,external_key,display_name,active) VALUES($1,$2,'t','Synthetic',true)").bind(tenant).bind(&application).execute(pool).await?;
    sqlx::query("INSERT INTO engine_accounts(id,tenant_id,external_key,display_name,active) VALUES($1,$2,'a','Synthetic',true)").bind(account).bind(tenant).execute(pool).await?;
    sqlx::query("INSERT INTO engine_principals(id,application,external_key,auth_issuer,auth_subject,active) VALUES($1,$2,'p','urn:test','p',true)").bind(principal).bind(&application).execute(pool).await?;
    sqlx::query("INSERT INTO engine_members(tenant_id,principal_id,application,active) VALUES($1,$2,$3,true)").bind(tenant).bind(principal).bind(&application).execute(pool).await?;
    sqlx::query("INSERT INTO engine_grants(tenant_id,account_id,principal_id,can_read,can_modify) VALUES($1,$2,$3,true,true)").bind(tenant).bind(account).bind(principal).execute(pool).await?;
    sqlx::query("INSERT INTO engine_folders(id,account_id,name,role,uid_validity,next_uid) VALUES($1,$2,'Inbox','inbox',1,1)").bind(folder).bind(account).execute(pool).await?;
    let actor = Actor {
        principal,
        tenant,
        subject: "p".into(),
    };
    let first = imported(
        &kernel,
        &actor,
        account,
        folder,
        b"Subject: Before capture\r\n\r\nFirst body",
    )
    .await?;
    let initial = kernel
        .mail_get(
            &actor,
            "Email",
            json!({"accountId":account,"ids":[],"properties":[]}),
        )
        .await?;
    let gate = Gated::new(kernel.blobs.clone());
    let mut gated = kernel.clone();
    gated.blobs = gate.clone();
    let reader = actor.clone();
    let task = tokio::spawn(async move {
        gated
            .mail_get(
                &reader,
                "Email",
                json!({"accountId":account,"fetchTextBodyValues":true}),
            )
            .await
    });
    gate.wait().await;
    assert_eq!(kernel.object_slots.available_permits(), 3);
    kernel
        .email_set(&actor, json!({"accountId":account,"destroy":[first["id"]]}))
        .await?;
    let second = imported(
        &kernel,
        &actor,
        account,
        folder,
        b"Subject: After capture\r\n\r\nSecond body",
    )
    .await?;
    gate.released.add_permits(1);
    let result = task.await??;
    assert_eq!(result["state"], initial["state"]);
    assert_eq!(result["list"], json!([]));
    assert_eq!(result["notFound"], json!([]));
    assert_eq!(gate.loads.load(Ordering::SeqCst), 1);
    let changes = kernel
        .mail_changes(
            &actor,
            "Email",
            json!({"accountId":account,"sinceState":result["state"]}),
        )
        .await?;
    assert!(
        changes["created"]
            .as_array()
            .unwrap()
            .contains(&second["id"])
    );
    assert!(
        changes["destroyed"]
            .as_array()
            .unwrap()
            .contains(&first["id"])
    );
    assert_eq!(kernel.object_slots.available_permits(), 4);

    // Neither a metadata-only nor empty read may touch objects, even with flags.
    let gate = Gated::new(kernel.blobs.clone());
    let mut metadata = kernel.clone();
    metadata.blobs = gate.clone();
    let before = kernel
        .mail_get(
            &actor,
            "Email",
            json!({"accountId":account,"ids":[],"properties":[]}),
        )
        .await?;
    for args in [
        json!({"accountId":account,"properties":["id","subject"],"fetchAllBodyValues":true}),
        json!({"accountId":account,"ids":[]}),
    ] {
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            metadata.mail_get(&actor, "Email", args),
        )
        .await??;
    }
    assert_eq!(gate.loads.load(Ordering::SeqCst), 0);
    let after = kernel
        .mail_get(
            &actor,
            "Email",
            json!({"accountId":account,"ids":[],"properties":[]}),
        )
        .await?;
    assert_eq!(before, after);

    // Missing or corrupt backing data cannot turn a live all-read object absent.
    for corrupt in [false, true] {
        let mut failed = kernel.clone();
        failed.blobs = Arc::new(FailedObjects(corrupt));
        assert_eq!(
            failed
                .mail_get(&actor, "Email", json!({"accountId":account}))
                .await
                .unwrap_err()
                .code,
            "unavailable"
        );
    }

    // The same post-I/O account check rejects revoked access without payload.
    let gate = Gated::new(kernel.blobs.clone());
    let mut gated = kernel.clone();
    gated.blobs = gate.clone();
    let reader = actor.clone();
    let task = tokio::spawn(async move {
        gated
            .mail_get(&reader, "Email", json!({"accountId":account,"ids":null}))
            .await
    });
    gate.wait().await;
    sqlx::query("UPDATE engine_grants SET can_read=false,can_modify=false WHERE account_id=$1 AND principal_id=$2").bind(account).bind(principal).execute(pool).await?;
    gate.released.add_permits(1);
    assert_eq!(task.await?.unwrap_err().code, "notFound");
    assert_eq!(kernel.object_slots.available_permits(), 4);
    pool.close().await;
    Ok(())
}
