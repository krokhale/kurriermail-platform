//! Real PostgreSQL phase-boundary probes; no provider calls or existing tenants.
use super::*;
use crate::{
    blob::FileBlobs,
    hosted::{
        auth::{Claims, TokenKind, Verified},
        store::resource_id,
    },
};
use std::{fs, sync::Arc, time::Duration};
const RAW: &[u8] = b"Subject: Synthetic unreadable copy fixture\r\nMessage-ID: <copy@example.invalid>\r\nContent-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG";

#[tokio::test]
#[ignore = "requires disposable engine_auth_test_* PostgreSQL; no AWS calls or sends"]
async fn denied_replay_closes_only_the_exact_pending_intent() {
    for source_denied in [true, false] {
        let f = Fixture::new().await;
        let args = f.move_args().await;
        let work = f.k.copy_start(&f.actor, args.clone()).await.unwrap();
        let receipt = work.journal.copy.clone();
        drop(work);
        let account = if source_denied { f.source } else { f.target };
        f.grant(account, false, false).await;
        let mut changed = args.clone();
        changed["create"]["notTheOriginalId"]["keywords"] = json!({});
        assert!(f.k.email_copy(&f.actor, changed).await.is_err());
        assert_eq!(f.phase(&args).await, "copyCommitted");
        let mut absent = args.clone();
        absent["kurrierClientMutationId"] = json!(Uuid::new_v4());
        assert!(f.k.email_copy(&f.actor, absent).await.is_err());
        assert_eq!(f.phase(&args).await, "copyCommitted");
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM engine_mail_mutations WHERE account_id=$1")
                .bind(f.target)
                .fetch_one(&f.k.pool)
                .await
                .unwrap();
        assert_eq!(count, 1);
        let error = f.k.email_copy(&f.actor, args.clone()).await.unwrap_err();
        assert_eq!(
            error.code,
            if source_denied {
                "fromAccountNotFound"
            } else {
                "notFound"
            }
        );
        assert_eq!(f.phase(&args).await, "complete");
        assert!(f.exists(f.source, f.email).await);
        let copies: i64 =
            sqlx::query_scalar("SELECT count(*) FROM engine_emails WHERE account_id=$1")
                .bind(f.target)
                .fetch_one(&f.k.pool)
                .await
                .unwrap();
        assert_eq!(copies, 1);
        f.grant(account, true, true).await;
        let replay = f.k.email_copy(&f.actor, args.clone()).await.unwrap();
        assert_eq!(replay["copy"], receipt);
        assert_eq!(replay["implicit"]["arguments"]["type"], "forbidden");
        assert!(f.exists(f.source, f.email).await);
        f.grant(account, false, false).await;
        assert!(f.k.email_copy(&f.actor, args.clone()).await.is_err());
        f.grant(account, true, true).await;
        assert_eq!(f.k.email_copy(&f.actor, args).await.unwrap(), replay);
    }
    // A denial cannot rewrite an already complete successful copy receipt.
    let f = Fixture::new().await;
    let args = f.args();
    let result = f.k.email_copy(&f.actor, args.clone()).await.unwrap();
    f.grant(f.source, false, false).await;
    assert!(f.k.email_copy(&f.actor, args.clone()).await.is_err());
    f.grant(f.source, true, true).await;
    assert_eq!(f.k.email_copy(&f.actor, args).await.unwrap(), result);

    // Actor resolution is a separate boundary: inactive membership rejects the
    // request before copy logic and cannot privately alter the operation row.
    let f = Fixture::new().await;
    let args = f.move_args().await;
    f.k.copy_start(&f.actor, args.clone()).await.unwrap();
    put(
        &f.k,
        &f.management,
        &format!(
            "/v1/tenants/{}/members/{}",
            f.actor.tenant, f.actor.principal
        ),
        json!({"active":false}),
    )
    .await;
    let now = Utc::now().timestamp();
    let verified = Verified {
        kind: TokenKind::Delegation,
        claims: Claims {
            iss: "urn:test:delegation".into(),
            aud: "urn:kurriermail:engine:data".into(),
            sub: "copy".into(),
            purpose: "user".into(),
            jti: Uuid::new_v4(),
            iat: now,
            exp: now + 60,
            nbf: None,
            actor_issuer: Some("https://auth.example.invalid".into()),
            tenant_id: Some(f.actor.tenant),
        },
        scopes: vec![],
    };
    assert_eq!(f.k.jmap(&verified,"http://127.0.0.1:1",json!({"using":[crate::hosted::jmap::CORE,crate::hosted::jmap::PREVIEW],"methodCalls":[["Email/copy",args,"copy"]]})).await.unwrap_err().code,"forbidden");
    assert_eq!(f.phase(&args).await, "copyCommitted");
    assert!(f.exists(f.source, f.email).await);
}
struct Fixture {
    k: Kernel,
    management: Verified,
    actor: Actor,
    source: Uuid,
    target: Uuid,
    target_folder: Uuid,
    email: Uuid,
    url: String,
    fingerprint: String,
    files: tempfile::TempDir,
}
async fn put(k: &Kernel, m: &Verified, path: &str, body: Value) -> Uuid {
    resource_id(
        &k.management_write(m, "PUT", path, &Uuid::new_v4().to_string(), &body)
            .await
            .unwrap()["resource"],
    )
    .unwrap()
}
impl Fixture {
    async fn new() -> Self {
        let url =
            fs::read_to_string(std::env::var("KURRIER_ENGINE_TEST_DATABASE_URL_FILE").unwrap())
                .unwrap();
        let parsed = url::Url::parse(url.trim()).unwrap();
        assert!(
            matches!(parsed.host_str(), Some("127.0.0.1" | "localhost"))
                && parsed.path().starts_with("/engine_auth_test_")
        );
        let files = tempfile::tempdir().unwrap();
        let app = format!("copy-test-{}", Uuid::new_v4());
        let fingerprint = format!("objects-{app}");
        let k = Kernel::connect(
            url.trim(),
            app,
            Arc::new(FileBlobs::new(files.path().join("objects")).unwrap()),
            fingerprint.clone(),
        )
        .await
        .unwrap();
        let now = Utc::now().timestamp();
        let management = Verified {
            kind: TokenKind::Management,
            claims: Claims {
                iss: "urn:test:management".into(),
                aud: "urn:kurriermail:engine:management".into(),
                sub: "copy-management".into(),
                purpose: "management".into(),
                jti: Uuid::new_v4(),
                iat: now,
                exp: now + 60,
                nbf: None,
                actor_issuer: None,
                tenant_id: None,
            },
            scopes: vec!["provision".into()],
        };
        let tenant = put(
            &k,
            &management,
            "/v1/tenants/copy",
            json!({"displayName":"Synthetic copy","active":true}),
        )
        .await;
        let principal = put(
            &k,
            &management,
            "/v1/principals/copy",
            json!({"authIssuer":"https://auth.example.invalid","authSubject":"copy","active":true}),
        )
        .await;
        put(
            &k,
            &management,
            &format!("/v1/tenants/{tenant}/members/{principal}"),
            json!({"active":true}),
        )
        .await;
        let source = put(
            &k,
            &management,
            &format!("/v1/tenants/{tenant}/accounts/source"),
            json!({"displayName":"Source","active":true}),
        )
        .await;
        let target = put(
            &k,
            &management,
            &format!("/v1/tenants/{tenant}/accounts/target"),
            json!({"displayName":"Target","active":true}),
        )
        .await;
        for account in [source, target] {
            put(
                &k,
                &management,
                &format!("/v1/tenants/{tenant}/accounts/{account}/grants/{principal}"),
                json!({"read":true,"modify":true,"sendAsAddressIds":[]}),
            )
            .await;
        }
        let actor = Actor {
            tenant,
            principal,
            subject: "copy".into(),
        };
        let source_folder: Uuid = sqlx::query_scalar(
            "SELECT id FROM engine_folders WHERE account_id=$1 AND role='inbox'",
        )
        .bind(source)
        .fetch_one(&k.pool)
        .await
        .unwrap();
        let target_folder = sqlx::query_scalar(
            "SELECT id FROM engine_folders WHERE account_id=$1 AND role='inbox'",
        )
        .bind(target)
        .fetch_one(&k.pool)
        .await
        .unwrap();
        let upload = k
            .upload(&actor, source, RAW.to_vec(), "message/rfc822")
            .await
            .unwrap();
        let imported=k.mail_import(&actor,json!({"accountId":source,"emails":{"original":{"blobId":upload["blobId"],"mailboxIds":{source_folder.to_string():true},"keywords":{"$seen":true},"receivedAt":"2020-01-02T03:04:05Z"}}})).await.unwrap();
        let email =
            Uuid::parse_str(imported["created"]["original"]["id"].as_str().unwrap()).unwrap();
        Self {
            k,
            management,
            actor,
            source,
            target,
            target_folder,
            email,
            url,
            fingerprint,
            files,
        }
    }
    fn args(&self) -> Value {
        json!({"fromAccountId":self.source,"accountId":self.target,"kurrierClientMutationId":Uuid::new_v4(),"create":{"notTheOriginalId":{"id":self.email,"mailboxIds":{self.target_folder.to_string():true}}}})
    }
    async fn move_args(&self) -> Value {
        let mut args = self.args();
        args["onSuccessDestroyOriginal"] = json!(true);
        args["destroyFromIfInState"] = self
            .k
            .mail_get(
                &self.actor,
                "Email",
                json!({"accountId":self.source,"ids":[],"properties":["id"]}),
            )
            .await
            .unwrap()["state"]
            .clone();
        args
    }
    async fn grant(&self, account: Uuid, read: bool, modify: bool) {
        put(
            &self.k,
            &self.management,
            &format!(
                "/v1/tenants/{}/accounts/{account}/grants/{}",
                self.actor.tenant, self.actor.principal
            ),
            json!({"read":read,"modify":modify,"sendAsAddressIds":[]}),
        )
        .await;
    }
    async fn exists(&self, account: Uuid, id: Uuid) -> bool {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM engine_emails WHERE account_id=$1 AND id=$2)",
        )
        .bind(account)
        .bind(id)
        .fetch_one(&self.k.pool)
        .await
        .unwrap()
    }
    async fn phase(&self, args: &Value) -> String {
        sqlx::query_scalar("SELECT result->>'phase' FROM engine_mail_mutations WHERE account_id=$1 AND principal_id=$2 AND mutation_id=$3").bind(self.target).bind(self.actor.principal).bind(Uuid::parse_str(args["kurrierClientMutationId"].as_str().unwrap()).unwrap()).fetch_one(&self.k.pool).await.unwrap()
    }
}
#[tokio::test]
#[ignore = "requires disposable engine_auth_test_* PostgreSQL; no AWS calls or sends"]
async fn malformed_metadata_copy_and_cleanup_bypass_object_capacity() {
    let f = Fixture::new().await;
    assert_eq!(
        f.k.mail_get(
            &f.actor,
            "Email",
            json!({"accountId":f.source,"ids":[f.email],"properties":["bodyStructure"]})
        )
        .await
        .unwrap_err()
        .code,
        "invalidData"
    );
    let slots =
        f.k.object_slots
            .clone()
            .acquire_many_owned(4)
            .await
            .unwrap();
    let args = f.args();
    let copied = tokio::time::timeout(
        Duration::from_secs(2),
        f.k.email_copy(&f.actor, args.clone()),
    )
    .await
    .unwrap()
    .unwrap();
    let id = Uuid::parse_str(
        copied["copy"]["created"]["notTheOriginalId"]["id"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_ne!(id, f.email);
    let metadata =
        f.k.mail_get(
            &f.actor,
            "Email",
            json!({"accountId":f.target,"ids":[id],"properties":["keywords","receivedAt"]}),
        )
        .await
        .unwrap();
    assert_eq!(metadata["list"][0]["keywords"], json!({"$seen":true}));
    assert_eq!(metadata["list"][0]["receivedAt"], "2020-01-02T03:04:05Z");
    let moved = tokio::time::timeout(
        Duration::from_secs(2),
        f.k.email_copy(&f.actor, f.move_args().await),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        moved["implicit"]["arguments"]["destroyed"],
        json!([f.email])
    );
    drop(slots);
    assert_eq!(
        f.k.download(&f.actor, f.target, &raw_blob_id(id))
            .await
            .unwrap()
            .0,
        RAW
    );
    assert_eq!(
        f.k.mail_get(
            &f.actor,
            "Email",
            json!({"accountId":f.target,"ids":[id],"properties":["bodyStructure"]})
        )
        .await
        .unwrap_err()
        .code,
        "invalidData"
    );
    assert_eq!(f.k.email_copy(&f.actor, args).await.unwrap(), copied);
}
#[tokio::test]
#[ignore = "requires disposable engine_auth_test_* PostgreSQL; no AWS calls or sends"]
async fn phase_restart_replay_and_cleanup_rollback_never_recopy() {
    let f = Fixture::new().await;
    let args = f.move_args().await;
    let work = f.k.copy_start(&f.actor, args.clone()).await.unwrap();
    let id = work.journal.copy["created"]["notTheOriginalId"]["id"].clone();
    assert_eq!(f.phase(&args).await, "copyCommitted");
    drop(work);
    let restarted = Kernel::connect(
        f.url.trim(),
        f.k.application.clone(),
        Arc::new(FileBlobs::new(f.files.path().join("objects")).unwrap()),
        f.fingerprint.clone(),
    )
    .await
    .unwrap();
    let result = restarted.email_copy(&f.actor, args.clone()).await.unwrap();
    assert_eq!(result["copy"]["created"]["notTheOriginalId"]["id"], id);
    assert_eq!(
        result["implicit"]["arguments"]["destroyed"],
        json!([f.email])
    );
    assert_eq!(
        restarted.email_copy(&f.actor, args.clone()).await.unwrap(),
        result
    );
    let mut changed = args;
    changed["create"]["notTheOriginalId"]["keywords"] = json!({});
    assert_eq!(
        restarted
            .email_copy(&f.actor, changed)
            .await
            .unwrap_err()
            .code,
        "idempotencyConflict"
    );

    let f = Fixture::new().await;
    let args = f.move_args().await;
    let work = f.k.copy_start(&f.actor, args.clone()).await.unwrap();
    let receipt = work.journal.copy.clone();
    drop(work);
    // Test-only DDL interpolates exclusively generated UUID identifiers/values.
    let constraint = format!("copy_fault_{}", Uuid::new_v4().simple());
    sqlx::query(sqlx::AssertSqlSafe(format!("ALTER TABLE engine_audit ADD CONSTRAINT {constraint} CHECK(action!='email.destroy' OR resource_id!='{}'::uuid)",f.email))).execute(&f.k.pool).await.unwrap();
    let result = f.k.email_copy(&f.actor, args.clone()).await.unwrap();
    assert_eq!(result["copy"], receipt);
    assert_eq!(result["implicit"]["arguments"]["type"], "serverFail");
    assert!(f.exists(f.source, f.email).await);
    assert_eq!(f.phase(&args).await, "copyCommitted");
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "ALTER TABLE engine_audit DROP CONSTRAINT {constraint}"
    )))
    .execute(&f.k.pool)
    .await
    .unwrap();
    let result = f.k.email_copy(&f.actor, args.clone()).await.unwrap();
    assert_eq!(result["copy"], receipt);
    assert_eq!(
        result["implicit"]["arguments"]["destroyed"],
        json!([f.email])
    );
    assert_eq!(f.phase(&args).await, "complete");
}
#[tokio::test]
#[ignore = "requires disposable engine_auth_test_* PostgreSQL; no AWS calls or sends"]
async fn observed_denials_and_destination_races_are_terminal() {
    for case in 0..4 {
        let f = Fixture::new().await;
        let args = f.move_args().await;
        let work = f.k.copy_start(&f.actor, args.clone()).await.unwrap();
        match case {
            0 => f.grant(f.source, false, false).await,
            1 => f.grant(f.target, true, false).await,
            2 => {
                put(
                    &f.k,
                    &f.management,
                    &format!(
                        "/v1/tenants/{}/members/{}",
                        f.actor.tenant, f.actor.principal
                    ),
                    json!({"active":false}),
                )
                .await;
            }
            _ => f.grant(f.source, true, false).await,
        }
        let denied = f.k.copy_cleanup(&f.actor, &work).await.unwrap();
        assert!(matches!(
            denied.implicit.as_ref().unwrap().name,
            ReplyName::Error
        ));
        assert_eq!(f.phase(&args).await, "complete");
        assert!(f.exists(f.source, f.email).await);
        assert!(f.k.email_copy(&f.actor, args.clone()).await.is_err() || case == 3);
        put(
            &f.k,
            &f.management,
            &format!(
                "/v1/tenants/{}/members/{}",
                f.actor.tenant, f.actor.principal
            ),
            json!({"active":true}),
        )
        .await;
        f.grant(f.source, true, true).await;
        f.grant(f.target, true, true).await;
        let replay = f.k.email_copy(&f.actor, args).await.unwrap();
        assert_eq!(
            replay["implicit"],
            serde_json::to_value(denied.implicit).unwrap()
        );
        assert!(f.exists(f.source, f.email).await);
    }
    let f = Fixture::new().await;
    let args = f.move_args().await;
    let work = f.k.copy_start(&f.actor, args.clone()).await.unwrap();
    let id = work.journal.copy["created"]["notTheOriginalId"]["id"].clone();
    f.k.email_set(&f.actor, json!({"accountId":f.target,"destroy":[id]}))
        .await
        .unwrap();
    let result = f.k.email_copy(&f.actor, args.clone()).await.unwrap();
    assert_eq!(
        result["implicit"]["arguments"]["notDestroyed"][f.email.to_string()]["type"],
        "forbidden"
    );
    assert!(f.exists(f.source, f.email).await);
    assert_eq!(f.k.email_copy(&f.actor, args).await.unwrap(), result);
    let f = Fixture::new().await;
    let args = f.move_args().await;
    f.k.copy_start(&f.actor, args.clone()).await.unwrap();
    f.k.email_set(
        &f.actor,
        json!({"accountId":f.source,"update":{f.email.to_string():{"keywords/$flagged":true}}}),
    )
    .await
    .unwrap();
    let result = f.k.email_copy(&f.actor, args).await.unwrap();
    assert_eq!(result["implicit"]["arguments"]["type"], "stateMismatch");
    assert!(f.exists(f.source, f.email).await);
}
#[tokio::test]
#[ignore = "requires disposable engine_auth_test_* PostgreSQL; no AWS calls or sends"]
async fn allocation_failure_rolls_back_all_first_phase_state() {
    let f = Fixture::new().await;
    let folder =
        f.k.mailbox_set(
            &f.actor,
            json!({"accountId":f.target,"create":{"overflow":{"name":"Overflow"}}}),
            &Map::new(),
        )
        .await
        .unwrap();
    let folder = Uuid::parse_str(folder["created"]["overflow"]["id"].as_str().unwrap()).unwrap();
    sqlx::query("UPDATE engine_folders SET next_uid=4294967295 WHERE id=$1")
        .bind(folder)
        .execute(&f.k.pool)
        .await
        .unwrap();
    let before: i64 = sqlx::query_scalar("SELECT next_uid FROM engine_folders WHERE id=$1")
        .bind(f.target_folder)
        .fetch_one(&f.k.pool)
        .await
        .unwrap();
    let mut args = f.args();
    args["create"]["zzzOverflow"] = json!({"id":f.email,"mailboxIds":{folder.to_string():true}});
    assert_eq!(
        f.k.email_copy(&f.actor, args.clone())
            .await
            .unwrap_err()
            .code,
        "unavailable"
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM engine_emails WHERE account_id=$1")
        .bind(f.target)
        .fetch_one(&f.k.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let after: i64 = sqlx::query_scalar("SELECT next_uid FROM engine_folders WHERE id=$1")
        .bind(f.target_folder)
        .fetch_one(&f.k.pool)
        .await
        .unwrap();
    assert_eq!(before, after);
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM engine_mail_mutations WHERE account_id=$1")
            .bind(f.target)
            .fetch_one(&f.k.pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
    assert!(f.exists(f.source, f.email).await);
}
