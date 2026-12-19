use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use mail_engine::{
    blob::FileBlobs,
    hosted::{
        auth::{Claims, TokenKind, Verified},
        client_auth::ClientProtocol,
        store::{Kernel, resource_id},
    },
};
use serde_json::{Value, json};
use std::{env, fs, sync::Arc};
use uuid::Uuid;

async fn put(
    kernel: &Kernel,
    management: &Verified,
    path: &str,
    body: Value,
) -> Result<Uuid, Box<dyn std::error::Error>> {
    Ok(resource_id(
        &kernel
            .management_write(management, "PUT", path, &Uuid::new_v4().to_string(), &body)
            .await?["resource"],
    )?)
}
#[tokio::test]
#[ignore = "requires a dedicated engine_auth_test_* PostgreSQL URL in KURRIER_ENGINE_TEST_DATABASE_URL_FILE"]
async fn client_credentials_and_remove_rejoin_are_current_and_independent()
-> Result<(), Box<dyn std::error::Error>> {
    let path = env::var("KURRIER_ENGINE_TEST_DATABASE_URL_FILE")?;
    let url = fs::read_to_string(path)?;
    let parsed = url::Url::parse(url.trim())?;
    assert!(
        matches!(parsed.host_str(), Some("127.0.0.1" | "localhost"))
            && parsed.path().starts_with("/engine_auth_test_"),
        "Dedicated disposable loopback authentication database required"
    );
    let temp = tempfile::tempdir()?;
    let application = format!("auth-test-{}", Uuid::new_v4());
    let kernel = Kernel::connect(
        url.trim(),
        application,
        Arc::new(FileBlobs::new(temp.path().join("blobs"))?),
        format!("test-{}", Uuid::new_v4()),
    )
    .await?;
    let now = chrono::Utc::now().timestamp();
    let management = Verified {
        kind: TokenKind::Management,
        claims: Claims {
            iss: "urn:kurriermail:web".into(),
            aud: "urn:kurriermail:engine:management".into(),
            sub: "kurriermail-web".into(),
            purpose: "management".into(),
            jti: Uuid::new_v4(),
            iat: now,
            exp: now + 60,
            nbf: None,
            actor_issuer: None,
            tenant_id: None,
        },
        scopes: vec!["provision".into(), "credentials".into()],
    };
    let tenant = put(
        &kernel,
        &management,
        "/v1/tenants/workspace",
        json!({"active":true,"displayName":"Synthetic authentication workspace"}),
    )
    .await?;
    let mut people = Vec::new();
    for user in ["alice", "bob"] {
        let p = put(
            &kernel,
            &management,
            &format!("/v1/principals/{user}"),
            json!({"authIssuer":"https://auth.engine.test","authSubject":user,"active":true}),
        )
        .await?;
        put(
            &kernel,
            &management,
            &format!("/v1/tenants/{tenant}/members/{p}"),
            json!({"active":true}),
        )
        .await?;
        people.push(p);
    }
    let shared = put(
        &kernel,
        &management,
        &format!("/v1/tenants/{tenant}/accounts/shared"),
        json!({"displayName":"Shared","active":true}),
    )
    .await?;
    let personal = put(
        &kernel,
        &management,
        &format!("/v1/tenants/{tenant}/accounts/personal"),
        json!({"displayName":"Personal","active":true}),
    )
    .await?;
    for p in &people {
        put(
            &kernel,
            &management,
            &format!("/v1/tenants/{tenant}/accounts/{shared}/grants/{p}"),
            json!({"read":true,"modify":true,"sendAsAddressIds":[]}),
        )
        .await?;
    }
    let alice = people[0];
    put(
        &kernel,
        &management,
        &format!("/v1/tenants/{tenant}/accounts/{personal}/grants/{alice}"),
        json!({"read":true,"modify":true,"sendAsAddressIds":[]}),
    )
    .await?;
    let mut credentials = Vec::new();
    for (n, p) in people.iter().enumerate() {
        let secret = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let id=put(&kernel,&management,&format!("/v1/tenants/{tenant}/credentials/device{n}"),json!({"principalId":p,"label":"Synthetic device","protocols":["imap","dav"],"secret":secret})).await?;
        credentials.push((id, secret));
    }
    let login = format!("c_{}.a_{shared}", credentials[0].0);
    let personal_login = format!("c_{}.a_{personal}", credentials[0].0);
    let peer_login = format!("c_{}.a_{shared}", credentials[1].0);
    let session = kernel
        .authenticate_client(&login, &credentials[0].1, ClientProtocol::Imap)
        .await?
        .expect("Authorized shared credential");
    assert!(
        kernel
            .authenticate_client(&login, "wrong", ClientProtocol::Imap)
            .await?
            .is_none()
    );
    assert!(
        kernel
            .authenticate_client(&login, &credentials[0].1, ClientProtocol::Smtp)
            .await?
            .is_none()
    );
    assert!(
        kernel
            .authenticate_client(
                &format!("c_{}", credentials[0].0),
                &credentials[0].1,
                ClientProtocol::Dav
            )
            .await?
            .is_some()
    );
    put(
        &kernel,
        &management,
        &format!("/v1/tenants/{tenant}/accounts/{shared}/grants/{alice}"),
        json!({"read":false,"modify":false,"sendAsAddressIds":[]}),
    )
    .await?;
    assert!(
        kernel
            .authenticate_client(&login, &credentials[0].1, ClientProtocol::Imap)
            .await?
            .is_none()
    );
    assert!(
        kernel
            .authenticate_client(&personal_login, &credentials[0].1, ClientProtocol::Imap)
            .await?
            .is_some()
    );
    let mut tx = kernel.pool.begin().await?;
    assert!(kernel.lock_client(&mut tx, &session, false).await.is_err());
    tx.rollback().await?;
    assert!(
        kernel
            .authenticate_client(&peer_login, &credentials[1].1, ClientProtocol::Imap)
            .await?
            .is_some()
    );
    put(
        &kernel,
        &management,
        &format!("/v1/tenants/{tenant}/accounts/{shared}/grants/{alice}"),
        json!({"read":true,"modify":true,"sendAsAddressIds":[]}),
    )
    .await?;
    assert!(
        kernel
            .authenticate_client(&login, &credentials[0].1, ClientProtocol::Imap)
            .await?
            .is_some()
    );
    put(
        &kernel,
        &management,
        &format!("/v1/tenants/{tenant}/members/{alice}"),
        json!({"active":false}),
    )
    .await?;
    assert!(
        kernel
            .authenticate_client(&login, &credentials[0].1, ClientProtocol::Imap)
            .await?
            .is_none()
    );
    put(
        &kernel,
        &management,
        &format!("/v1/tenants/{tenant}/members/{alice}"),
        json!({"active":true}),
    )
    .await?;
    put(
        &kernel,
        &management,
        &format!("/v1/tenants/{tenant}/accounts/{shared}/grants/{alice}"),
        json!({"read":true,"modify":true,"sendAsAddressIds":[]}),
    )
    .await?;
    assert!(
        kernel
            .authenticate_client(&login, &credentials[0].1, ClientProtocol::Imap)
            .await?
            .is_none()
    );
    let mut tx = kernel.pool.begin().await?;
    assert!(kernel.lock_client(&mut tx, &session, false).await.is_err());
    tx.rollback().await?;
    let new_secret = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
    let new_credential=put(&kernel,&management,&format!("/v1/tenants/{tenant}/credentials/new-device"),json!({"principalId":alice,"label":"New synthetic device","protocols":["imap"],"secret":new_secret})).await?;
    assert!(
        kernel
            .authenticate_client(
                &format!("c_{new_credential}.a_{shared}"),
                &new_secret,
                ClientProtocol::Imap
            )
            .await?
            .is_some()
    );
    assert!(
        kernel
            .authenticate_client(&peer_login, &credentials[1].1, ClientProtocol::Imap)
            .await?
            .is_some()
    );
    kernel.pool.close().await;
    Ok(())
}

struct Gate {
    armed: std::sync::atomic::AtomicBool,
    put_armed: std::sync::atomic::AtomicBool,
    entered: tokio::sync::Notify,
    released: std::sync::Mutex<bool>,
    changed: std::sync::Condvar,
}
struct GateBlobs {
    inner: FileBlobs,
    gate: Arc<Gate>,
}
impl mail_engine::blob::BlobStorage for GateBlobs {
    fn identity(&self) -> String {
        "owned-test-gate".into()
    }
    fn put(&self, hash: &str, bytes: &[u8]) -> anyhow::Result<()> {
        if self
            .gate
            .put_armed
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            self.gate.entered.notify_one();
            let mut released = self.gate.released.lock().unwrap();
            while !*released {
                released = self.gate.changed.wait(released).unwrap();
            }
        }
        self.inner.put(hash, bytes)
    }
    fn load(&self, hash: &str) -> anyhow::Result<Option<Vec<u8>>> {
        if self.gate.armed.load(std::sync::atomic::Ordering::SeqCst) {
            self.gate.entered.notify_one();
            let mut released = self.gate.released.lock().unwrap();
            while !*released {
                released = self.gate.changed.wait(released).unwrap();
            }
        }
        self.inner.load(hash)
    }
}
struct Release(Arc<Gate>);
impl Drop for Release {
    fn drop(&mut self) {
        *self.0.released.lock().unwrap() = true;
        self.0.changed.notify_all();
    }
}
#[tokio::test]
#[ignore = "requires a dedicated engine_auth_test_* PostgreSQL URL in KURRIER_ENGINE_TEST_DATABASE_URL_FILE"]
async fn guarded_import_checks_state_after_object_io_and_commits_batch_atomically()
-> Result<(), Box<dyn std::error::Error>> {
    use mail_engine::hosted::store::Actor;
    use std::sync::atomic::{AtomicBool, Ordering};
    let url = fs::read_to_string(env::var("KURRIER_ENGINE_TEST_DATABASE_URL_FILE")?)?;
    let parsed = url::Url::parse(url.trim())?;
    assert!(
        matches!(parsed.host_str(), Some("127.0.0.1" | "localhost"))
            && parsed.path().starts_with("/engine_auth_test_"),
        "Dedicated disposable authentication database required"
    );
    let temp = tempfile::tempdir()?;
    let gate = Arc::new(Gate {
        armed: AtomicBool::new(false),
        put_armed: AtomicBool::new(false),
        entered: tokio::sync::Notify::new(),
        released: std::sync::Mutex::new(false),
        changed: std::sync::Condvar::new(),
    });
    let release = Release(gate.clone());
    let blobs = Arc::new(GateBlobs {
        inner: FileBlobs::new(temp.path().join("blobs"))?,
        gate: gate.clone(),
    });
    let kernel = Kernel::connect(
        url.trim(),
        format!("import-test-{}", Uuid::new_v4()),
        blobs,
        format!("test-{}", Uuid::new_v4()),
    )
    .await?;
    let now = chrono::Utc::now().timestamp();
    let management = Verified {
        kind: TokenKind::Management,
        claims: Claims {
            iss: "urn:kurriermail:web".into(),
            aud: "urn:kurriermail:engine:management".into(),
            sub: "kurriermail-web".into(),
            purpose: "management".into(),
            jti: Uuid::new_v4(),
            iat: now,
            exp: now + 60,
            nbf: None,
            actor_issuer: None,
            tenant_id: None,
        },
        scopes: vec!["provision".into(), "credentials".into()],
    };
    let tenant = put(
        &kernel,
        &management,
        "/v1/tenants/workspace",
        json!({"active":true,"displayName":"Synthetic import workspace"}),
    )
    .await?;
    let principal = put(
        &kernel,
        &management,
        "/v1/principals/alice",
        json!({"authIssuer":"https://auth.engine.test","authSubject":"alice","active":true}),
    )
    .await?;
    put(
        &kernel,
        &management,
        &format!("/v1/tenants/{tenant}/members/{principal}"),
        json!({"active":true}),
    )
    .await?;
    let account = put(
        &kernel,
        &management,
        &format!("/v1/tenants/{tenant}/accounts/mail"),
        json!({"active":true,"displayName":"Mail"}),
    )
    .await?;
    put(
        &kernel,
        &management,
        &format!("/v1/tenants/{tenant}/accounts/{account}/grants/{principal}"),
        json!({"read":true,"modify":true,"sendAsAddressIds":[]}),
    )
    .await?;
    let actor = Actor {
        principal,
        tenant,
        subject: "alice".into(),
    };
    let inbox: Uuid =
        sqlx::query_scalar("SELECT id FROM engine_folders WHERE account_id=$1 AND role='inbox'")
            .bind(account)
            .fetch_one(&kernel.pool)
            .await?;
    let upload=kernel.upload(&actor,account,b"From: sender@engine.test\r\nContent-Type: text/plain\r\n\r\nOwned concurrency fixture.\r\n".to_vec(),"message/rfc822").await?;
    let first=kernel.mail_import(&actor,json!({"accountId":account,"emails":{"one":{"blobId":upload["blobId"],"mailboxIds":{inbox.to_string():true}}}})).await?;
    let email = first["created"]["one"]["id"].as_str().unwrap().to_string();
    let before = first["newState"].clone();
    gate.armed.store(true, Ordering::SeqCst);
    let owned_kernel = kernel.clone();
    let owned_actor = actor.clone();
    let blob = upload["blobId"].clone();
    let task = tokio::spawn(async move {
        owned_kernel.mail_import(&owned_actor,json!({"accountId":account,"ifInState":before,"emails":{"two":{"blobId":blob,"mailboxIds":{inbox.to_string():true}},"three":{"blobId":blob,"mailboxIds":{inbox.to_string():true}}}})).await
    });
    tokio::time::timeout(std::time::Duration::from_secs(3), gate.entered.notified()).await?;
    kernel
        .email_set(
            &actor,
            json!({"accountId":account,"update":{email.clone():{"keywords/$seen":true}}}),
        )
        .await?;
    drop(release);
    let result = tokio::time::timeout(std::time::Duration::from_secs(5), task).await??;
    assert!(result.is_err_and(|e| e.code == "stateMismatch"));
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM engine_emails WHERE account_id=$1")
        .bind(account)
        .fetch_one(&kernel.pool)
        .await?;
    assert_eq!(count, 1);
    // A slow object read must not hold tenant locks or return data after revocation.
    gate.armed.store(false, Ordering::SeqCst);
    while tokio::time::timeout(std::time::Duration::from_millis(1), gate.entered.notified())
        .await
        .is_ok()
    {}
    *gate.released.lock().unwrap() = false;
    let read_release = Release(gate.clone());
    gate.armed.store(true, Ordering::SeqCst);
    let owned_kernel = kernel.clone();
    let owned_actor = actor.clone();
    let download = tokio::spawn(async move {
        owned_kernel
            .download(&owned_actor, account, &format!("e_{email}"))
            .await
    });
    tokio::time::timeout(std::time::Duration::from_secs(3), gate.entered.notified()).await?;
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        put(
            &kernel,
            &management,
            &format!("/v1/tenants/{tenant}/accounts/{account}/grants/{principal}"),
            json!({"read":false,"modify":false,"sendAsAddressIds":[]}),
        ),
    )
    .await??;
    drop(read_release);
    let read_result = tokio::time::timeout(std::time::Duration::from_secs(5), download).await??;
    assert!(read_result.is_err_and(|e| e.code == "notFound"));
    put(
        &kernel,
        &management,
        &format!("/v1/tenants/{tenant}/accounts/{account}/grants/{principal}"),
        json!({"read":true,"modify":true,"sendAsAddressIds":[]}),
    )
    .await?;
    while tokio::time::timeout(std::time::Duration::from_millis(1), gate.entered.notified())
        .await
        .is_ok()
    {}
    *gate.released.lock().unwrap() = false;
    let cancellation_release = Release(gate.clone());
    let owned_kernel = kernel.clone();
    let owned_actor = actor.clone();
    let download_blob = upload["blobId"].as_str().unwrap().to_owned();
    let cancelled = tokio::spawn(async move {
        owned_kernel
            .download(&owned_actor, account, &download_blob)
            .await
    });
    tokio::time::timeout(std::time::Duration::from_secs(3), gate.entered.notified()).await?;
    assert_eq!(kernel.object_slots.available_permits(), 3);
    cancelled.abort();
    assert!(cancelled.await.unwrap_err().is_cancelled());
    assert_eq!(
        kernel.object_slots.available_permits(),
        3,
        "blocking work is still held at the gate; its concurrency slot must remain occupied"
    );
    drop(cancellation_release);
    for _ in 0..100 {
        if kernel.object_slots.available_permits() == 4 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(kernel.object_slots.available_permits(), 4);
    // Cancellation during blocking publication and its separate readback also
    // retains the same job lease until the actual underlying operation finishes.
    for publication in [true, false] {
        while tokio::time::timeout(std::time::Duration::from_millis(1), gate.entered.notified())
            .await
            .is_ok()
        {}
        *gate.released.lock().unwrap() = false;
        gate.armed.store(!publication, Ordering::SeqCst);
        gate.put_armed.store(publication, Ordering::SeqCst);
        let release = Release(gate.clone());
        let owned = kernel.clone();
        let task = tokio::spawn(async move {
            owned
                .put_bytes(format!("Synthetic cancellation {}", Uuid::new_v4()).into_bytes())
                .await
        });
        tokio::time::timeout(std::time::Duration::from_secs(3), gate.entered.notified()).await?;
        assert_eq!(kernel.object_slots.available_permits(), 3);
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert_eq!(
            kernel.object_slots.available_permits(),
            3,
            "blocking publication/readback retains its job lease after caller cancellation"
        );
        drop(release);
        for _ in 0..100 {
            if kernel.object_slots.available_permits() == 4 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(kernel.object_slots.available_permits(), 4);
    }
    let fixture_email = first["created"]["one"]["id"].as_str().unwrap().to_string();
    gate.armed.store(true, Ordering::SeqCst);
    gate.put_armed.store(false, Ordering::SeqCst);
    while tokio::time::timeout(std::time::Duration::from_millis(1), gate.entered.notified())
        .await
        .is_ok()
    {}
    // Metadata-only reads must never enter the object gate.
    let metadata = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        kernel.mail_get(
            &actor,
            "Email",
            json!({"accountId":account,"ids":[fixture_email],"properties":["id","subject"]}),
        ),
    )
    .await??;
    assert_eq!(metadata["list"].as_array().unwrap().len(), 1);
    assert!(
        tokio::time::timeout(
            std::time::Duration::from_millis(10),
            gate.entered.notified()
        )
        .await
        .is_err()
    );
    for revoke in [true, false] {
        while tokio::time::timeout(std::time::Duration::from_millis(1), gate.entered.notified())
            .await
            .is_ok()
        {}
        *gate.released.lock().unwrap() = false;
        let release = Release(gate.clone());
        let (owned, owner, eid) = (kernel.clone(), actor.clone(), fixture_email.clone());
        let part =
            tokio::spawn(
                async move { owned.download(&owner, account, &format!("p_{eid}_1")).await },
            );
        let (owned, owner, eid) = (kernel.clone(), actor.clone(), fixture_email.clone());
        let view = tokio::spawn(async move {
            owned
                .mail_get(
                    &owner,
                    "Email",
                    json!({"accountId":account,"ids":[eid],"properties":["id","bodyStructure"]}),
                )
                .await
        });
        tokio::time::timeout(std::time::Duration::from_secs(3), gate.entered.notified()).await?;
        if revoke {
            tokio::time::timeout(
                std::time::Duration::from_secs(2),
                put(
                    &kernel,
                    &management,
                    &format!("/v1/tenants/{tenant}/accounts/{account}/grants/{principal}"),
                    json!({"read":false,"modify":false,"sendAsAddressIds":[]}),
                ),
            )
            .await??;
        } else {
            tokio::time::timeout(
                std::time::Duration::from_secs(2),
                kernel.email_set(
                    &actor,
                    json!({"accountId":account,"destroy":[fixture_email]}),
                ),
            )
            .await??;
        }
        drop(release);
        assert!(
            tokio::time::timeout(std::time::Duration::from_secs(5), part)
                .await??
                .is_err_and(|e| e.code == "notFound")
        );
        let result = tokio::time::timeout(std::time::Duration::from_secs(5), view).await??;
        if revoke {
            assert!(result.is_err_and(|e| e.code == "notFound"));
            put(
                &kernel,
                &management,
                &format!("/v1/tenants/{tenant}/accounts/{account}/grants/{principal}"),
                json!({"read":true,"modify":true,"sendAsAddressIds":[]}),
            )
            .await?;
        } else {
            let result = result?;
            assert!(result["list"].as_array().unwrap().is_empty());
            assert_eq!(result["notFound"], json!([fixture_email]));
        }
    }
    gate.armed.store(false, Ordering::SeqCst);
    let next=kernel.mail_import(&actor,json!({"accountId":account,"emails":{"again":{"blobId":upload["blobId"],"mailboxIds":{inbox.to_string():true}}}})).await?;
    let eid = next["created"]["again"]["id"].as_str().unwrap().to_string();
    while tokio::time::timeout(std::time::Duration::from_millis(1), gate.entered.notified())
        .await
        .is_ok()
    {}
    *gate.released.lock().unwrap() = false;
    let release = Release(gate.clone());
    gate.armed.store(true, Ordering::SeqCst);
    let (owned, owner) = (kernel.clone(), actor.clone());
    let cancelled = tokio::spawn(async move {
        owned
            .mail_get(
                &owner,
                "Email",
                json!({"accountId":account,"ids":[eid],"properties":["bodyStructure"]}),
            )
            .await
    });
    tokio::time::timeout(std::time::Duration::from_secs(3), gate.entered.notified()).await?;
    cancelled.abort();
    assert!(cancelled.await.unwrap_err().is_cancelled());
    assert_eq!(
        kernel.object_slots.available_permits(),
        3,
        "cancelled MIME inspection retains its blocking-read capacity"
    );
    drop(release);
    for _ in 0..100 {
        if kernel.object_slots.available_permits() == 4 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(kernel.object_slots.available_permits(), 4);
    kernel.pool.close().await;
    Ok(())
}
