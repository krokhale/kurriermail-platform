//! Fault-state probes use a disposable database and no SES network sends.
use super::{
    auth::{Claims, TokenKind, Verified},
    provider::{BoundProvider, delivery},
    store::{Actor, Kernel, resource_id},
};
use crate::{
    aws_mail::{Config, Provider, SendOutcome},
    blob::FileBlobs,
};
use serde_json::{Value, json};
use sqlx::Row;
use std::{fs, sync::Arc};
use uuid::Uuid;
async fn put(k: &Kernel, m: &Verified, path: &str, value: Value) -> Uuid {
    resource_id(
        &k.management_write(m, "PUT", path, &Uuid::new_v4().to_string(), &value)
            .await
            .unwrap()["resource"],
    )
    .unwrap()
}
struct Fixture {
    kernel: Kernel,
    management: Verified,
    actor: Actor,
    account: Uuid,
    address: Uuid,
    sender: String,
    _files: tempfile::TempDir,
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
        let app = format!("provider-test-{}", Uuid::new_v4());
        let mut kernel = Kernel::connect(
            url.trim(),
            app.clone(),
            Arc::new(FileBlobs::new(files.path().join("objects")).unwrap()),
            format!("provider-test-{}", Uuid::new_v4()),
        )
        .await
        .unwrap();
        let now = chrono::Utc::now().timestamp();
        let management = Verified {
            kind: TokenKind::Management,
            claims: Claims {
                iss: "urn:test:management".into(),
                aud: "urn:kurriermail:engine:management".into(),
                sub: "test-management".into(),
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
            "/v1/tenants/test",
            json!({"displayName":"Provider fault fixture","active":true}),
        )
        .await;
        let principal=put(&kernel,&management,"/v1/principals/alice",json!({"authIssuer":"https://auth.example.invalid","authSubject":"alice","active":true})).await;
        put(
            &kernel,
            &management,
            &format!("/v1/tenants/{tenant}/members/{principal}"),
            json!({"active":true}),
        )
        .await;
        let account = put(
            &kernel,
            &management,
            &format!("/v1/tenants/{tenant}/accounts/support"),
            json!({"displayName":"Support","active":true}),
        )
        .await;
        let sender = format!("sender-{}@engine-dev.kurriermail.com", Uuid::new_v4());
        let address = put(
            &kernel,
            &management,
            &format!("/v1/tenants/{tenant}/addresses/support"),
            json!({"accountId":account,"email":sender,"active":true}),
        )
        .await;
        put(
            &kernel,
            &management,
            &format!("/v1/tenants/{tenant}/accounts/{account}/grants/{principal}"),
            json!({"read":true,"modify":true,"sendAsAddressIds":[address]}),
        )
        .await;
        let config:Config=serde_json::from_value(json!({"version":1,"application":app,"tenantId":tenant,"awsAccountId":"000000000000","region":"eu-west-1","domain":"engine-dev.kurriermail.com","transport":"ses-all","configurationSet":"owned-dev","receiptRuleArn":"arn:aws:ses:eu-west-1:000000000000:receipt-rule-set/owned-dev:receipt-rule/owned-dev","arrival":{"bucket":"owned-dev-arrival","prefix":"inbound/"},"inbound":{"queueUrl":"https://sqs.eu-west-1.amazonaws.com/000000000000/owned-inbound","topicArn":"arn:aws:sns:eu-west-1:000000000000:owned-inbound"},"feedback":{"queueUrl":"https://sqs.eu-west-1.amazonaws.com/000000000000/owned-feedback","topicArn":"arn:aws:sns:eu-west-1:000000000000:owned-feedback"}})).unwrap();
        // Explicit no-credentials clients are never sent a request by this state probe.
        let sdk = aws_config::defaults(aws_config::BehaviorVersion::latest())
            .region(aws_config::Region::new("eu-west-1"))
            .no_credentials()
            .load()
            .await;
        let adapter = Provider {
            config,
            ses: aws_sdk_sesv2::Client::new(&sdk),
            sqs: aws_sdk_sqs::Client::new(&sdk),
            s3: aws_sdk_s3::Client::new(&sdk),
        };
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO engine_provider_instances(id,application,tenant_id,external_key,kind,fingerprint,domain,aws_account_id,region) VALUES($1,$2,$3,'test','ses',$4,'engine-dev.kurriermail.com','000000000000','eu-west-1')").bind(id).bind(&app).bind(tenant).bind(adapter.config.fingerprint().unwrap()).execute(&kernel.pool).await.unwrap();
        kernel.provider = Some(Arc::new(BoundProvider { id, adapter }));
        Self {
            kernel,
            management,
            actor: Actor {
                tenant,
                principal,
                subject: "alice".into(),
            },
            account,
            address,
            sender,
            _files: files,
        }
    }
    async fn grant(&self, send: bool) {
        put(&self.kernel,&self.management,&format!("/v1/tenants/{}/accounts/{}/grants/{}",self.actor.tenant,self.account,self.actor.principal),json!({"read":true,"modify":true,"sendAsAddressIds":if send{vec![self.address]}else{vec![]}})).await;
    }
    async fn submit(&self) -> (Uuid, Value, Uuid) {
        let folders = sqlx::query("SELECT id,role FROM engine_folders WHERE account_id=$1")
            .bind(self.account)
            .fetch_all(&self.kernel.pool)
            .await
            .unwrap();
        let drafts = folders
            .iter()
            .find(|r| r.get::<Option<String>, _>("role").as_deref() == Some("drafts"))
            .unwrap()
            .get::<Uuid, _>("id");
        let sent = folders
            .iter()
            .find(|r| r.get::<Option<String>, _>("role").as_deref() == Some("sent"))
            .unwrap()
            .get::<Uuid, _>("id");
        let saved=self.kernel.draft_set(&self.actor,json!({"accountId":self.account,"kurrierClientMutationId":Uuid::new_v4(),"create":{"draft":{"from":[{"email":self.sender,"name":"Support"}],"to":[{"email":"success@simulator.amazonses.com"}],"bcc":[{"email":self.sender}],"subject":"Provider states","textBody":[{"partId":"text","type":"text/plain"}],"bodyValues":{"text":{"value":"Synthetic fault-state probe"}},"mailboxIds":{drafts.to_string():true},"keywords":{"$draft":true}}}})).await.unwrap();
        let email = Uuid::parse_str(saved["created"]["draft"]["id"].as_str().unwrap()).unwrap();
        let args = json!({"accountId":self.account,"kurrierClientMutationId":Uuid::new_v4(),"create":{"send":{"emailId":email,"identityId":self.address}},"onSuccessUpdateEmail":{"#send":{format!("mailboxIds/{drafts}"):null,format!("mailboxIds/{sent}"):true,"keywords/$draft":null}}});
        let result = self
            .kernel
            .submission_set(&self.actor, args.clone())
            .await
            .unwrap();
        assert_eq!(
            result["submission"]["created"]["send"]["kurrierDelivery"]["recipientResults"]
                .as_object()
                .unwrap()
                .len(),
            2
        );
        (
            Uuid::parse_str(
                result["submission"]["created"]["send"]["id"]
                    .as_str()
                    .unwrap(),
            )
            .unwrap(),
            args,
            email,
        )
    }
    async fn candidate(&self, id: Uuid) -> sqlx::postgres::PgRow {
        sqlx::query("SELECT s.*,p.auth_subject FROM engine_submissions s JOIN engine_principals p ON p.id=s.principal_id WHERE s.id=$1").bind(id).fetch_one(&self.kernel.pool).await.unwrap()
    }
    fn feedback(&self, attempt: Uuid, kind: &str, recipients: Vec<&str>) -> Value {
        let part = match kind {
            "Delivery" => "delivery",
            "Bounce" => "bounce",
            "Complaint" => "complaint",
            _ => "mail",
        };
        let mut event = json!({"eventType":kind,"mail":{"messageId":"opaque-provider-id","timestamp":"2026-12-19T01:00:00Z","source":self.sender,"sendingAccountId":"000000000000","destination":["success@simulator.amazonses.com",self.sender],"tags":{"ses:configuration-set":["owned-dev"],"engine-attempt":[attempt.to_string()]},"commonHeaders":{"messageId":"<opaque-provider-id@eu-west-1.amazonses.com>"}}});
        event[part] = if kind == "Delivery" {
            json!({"timestamp":"2026-12-19T01:01:00Z","recipients":recipients})
        } else {
            json!({"timestamp":"2026-12-19T01:02:00Z",if kind=="Bounce"{"bouncedRecipients"}else{"complainedRecipients"}:recipients.into_iter().map(|email|json!({"emailAddress":email})).collect::<Vec<_>>()})
        };
        event
    }
}
#[tokio::test]
#[ignore = "requires a disposable engine_auth_test_* PostgreSQL database; no AWS sends"]
async fn ses_claim_replay_uncertainty_late_feedback_and_current_grants() {
    let f = Fixture::new().await;
    let (denied, args, _) = f.submit().await;
    f.grant(false).await;
    assert!(
        f.kernel
            .claim_ses(&f.candidate(denied).await)
            .await
            .unwrap()
            .is_none()
    );
    f.grant(true).await;
    let replay = f.kernel.submission_set(&f.actor, args).await.unwrap();
    assert_eq!(
        replay["submission"]["created"]["send"]["id"],
        denied.to_string()
    );
    assert_eq!(delivery(&f.candidate(denied).await)["status"], "failed");
    let (id, _, eid) = f.submit().await;
    let candidate = f.candidate(id).await;
    let (a, b) = tokio::join!(
        f.kernel.claim_ses(&candidate),
        f.kernel.claim_ses(&candidate)
    );
    let attempts = [a.unwrap(), b.unwrap()];
    assert_eq!(attempts.iter().filter(|a| a.is_some()).count(), 1);
    let attempt = attempts.into_iter().flatten().next().unwrap();
    f.kernel
        .finish_ses(attempt, SendOutcome::Uncertain)
        .await
        .unwrap();
    assert_eq!(delivery(&f.candidate(id).await)["status"], "uncertain");
    assert!(!f.kernel.dispatch_ses_one().await.unwrap());
    // Process death after a committed claim also becomes uncertain without I/O.
    sqlx::query("UPDATE engine_provider_attempts SET status='dispatching',lease_until=now()-interval '1 second' WHERE id=$1").bind(attempt).execute(&f.kernel.pool).await.unwrap();
    assert!(f.kernel.dispatch_ses_one().await.unwrap());
    assert_eq!(delivery(&f.candidate(id).await)["status"], "uncertain");
    let before = f
        .kernel
        .load_bytes(candidate.get("source_hash"))
        .await
        .unwrap();
    let wire = f
        .kernel
        .load_bytes(candidate.get("delivery_hash"))
        .await
        .unwrap();
    assert!(String::from_utf8(before.clone()).unwrap().contains("Bcc:"));
    assert!(!String::from_utf8(wire).unwrap().contains("Bcc:"));
    put(
        &f.kernel,
        &f.management,
        &format!(
            "/v1/tenants/{}/members/{}",
            f.actor.tenant, f.actor.principal
        ),
        json!({"active":false}),
    )
    .await;
    let event = f.feedback(attempt, "Delivery", vec!["success@simulator.amazonses.com"]);
    f.kernel
        .ingest_ses_feedback("sns1", event.clone())
        .await
        .unwrap();
    f.kernel
        .ingest_ses_feedback("sns-duplicate", event)
        .await
        .unwrap();
    assert_eq!(
        delivery(&f.candidate(id).await)["status"],
        "providerAccepted"
    );
    f.kernel
        .finish_ses(attempt, SendOutcome::Accepted("opaque-provider-id".into()))
        .await
        .unwrap();
    f.kernel
        .ingest_ses_feedback(
            "sns2",
            f.feedback(attempt, "Bounce", vec![f.sender.as_str()]),
        )
        .await
        .unwrap();
    f.kernel
        .ingest_ses_feedback(
            "sns3",
            f.feedback(
                attempt,
                "Complaint",
                vec!["success@simulator.amazonses.com"],
            ),
        )
        .await
        .unwrap();
    let delivery = delivery(&f.candidate(id).await);
    assert_eq!(delivery["status"], "deliveryIssue");
    assert_eq!(delivery["recipientResults"].as_object().unwrap().len(), 2);
    assert!(
        delivery["recipientResults"]["success@simulator.amazonses.com"]["smtpAcceptedAt"]
            .is_string()
    );
    assert!(
        delivery["recipientResults"]["success@simulator.amazonses.com"]["complainedAt"].is_string()
    );
    assert!(delivery["recipientResults"][&f.sender]["bouncedAt"].is_string());
    assert_eq!(
        f.kernel
            .load_bytes(candidate.get("source_hash"))
            .await
            .unwrap(),
        before
    );
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM engine_provider_attempts WHERE submission_id=$1")
            .bind(id)
            .fetch_one(&f.kernel.pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM engine_provider_feedback WHERE attempt_id=$1")
            .bind(attempt)
            .fetch_one(&f.kernel.pool)
            .await
            .unwrap();
    assert_eq!(count, 3);
    let thread: Uuid = sqlx::query_scalar("SELECT thread_id FROM engine_emails WHERE id=$1")
        .bind(eid)
        .fetch_one(&f.kernel.pool)
        .await
        .unwrap();
    let alias:Uuid=sqlx::query_scalar("SELECT thread_id FROM engine_thread_keys WHERE account_id=$1 AND message_hash=encode(sha256(convert_to('opaque-provider-id@eu-west-1.amazonses.com','UTF8')),'hex')").bind(f.account).fetch_one(&f.kernel.pool).await.unwrap();
    assert_eq!(thread, alias);
    let mut tx = f.kernel.pool.begin().await.unwrap();
    assert!(
        f.kernel
            .lock_account(&mut tx, &f.actor, f.account, false)
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();
    f.kernel.pool.close().await;
}

#[tokio::test]
#[ignore = "requires private SES dev configuration plus disposable PG; writes only synthetic inbound/engine-tests-* objects, never sends mail"]
async fn ses_real_arrival_versions_partial_routes_quarantine_and_replay() {
    use aws_sdk_s3::primitives::ByteStream;
    let path = std::env::var("KURRIER_ENGINE_TEST_SES_CONFIG_FILE").unwrap();
    let private = Config::read(std::path::Path::new(&path)).unwrap();
    assert!(
        private
            .arrival
            .bucket
            .starts_with("kurriermail-platform-dev-")
            && private.arrival.bucket.ends_with("-arrival")
    );
    let mut f = Fixture::new().await;
    let mut config = serde_json::to_value(private).unwrap();
    config["application"] = json!(f.kernel.application);
    config["tenantId"] = json!(f.actor.tenant);
    let config: Config = serde_json::from_value(config).unwrap();
    let adapter = Provider::connect(config).await.unwrap();
    let pid = f.kernel.provider.as_ref().unwrap().id;
    sqlx::query(
        "UPDATE engine_provider_instances SET fingerprint=$1,aws_account_id=$2 WHERE id=$3",
    )
    .bind(adapter.config.fingerprint().unwrap())
    .bind(&adapter.config.aws_account_id)
    .bind(pid)
    .execute(&f.kernel.pool)
    .await
    .unwrap();
    f.kernel.provider = Some(Arc::new(BoundProvider { id: pid, adapter }));
    let p = f.kernel.provider.as_ref().unwrap();
    put(
        &f.kernel,
        &f.management,
        &format!("/v1/tenants/{}/addresses/alias", f.actor.tenant),
        json!({"accountId":f.account,"email":"alias@engine-dev.kurriermail.com","active":true}),
    )
    .await;
    put(
        &f.kernel,
        &f.management,
        &format!("/v1/tenants/{}/addresses/inbound-support", f.actor.tenant),
        json!({"accountId":f.account,"email":"support@engine-dev.kurriermail.com","active":true}),
    )
    .await;
    let base = format!(
        "{}engine-tests-{}/",
        p.adapter.config.arrival.prefix,
        Uuid::new_v4()
    );
    let raw=b"From: sender@example.invalid\r\nTo: forged@other.example.invalid\r\nMessage-ID: <independent-receipt@example.invalid>\r\nSubject: Synthetic inbound bytes\r\nContent-Type: text/plain\r\n\r\nExact synthetic inbound body.\r\n".to_vec();
    let upload = |key: String, bytes: Vec<u8>| async {
        p.adapter
            .s3
            .put_object()
            .bucket(&p.adapter.config.arrival.bucket)
            .key(key)
            .expected_bucket_owner(&p.adapter.config.aws_account_id)
            .body(ByteStream::from(bytes))
            .send()
            .await
            .unwrap();
    };
    let event = |id: &str, key: &str, virus: &str, spam: &str| json!({"mail":{"messageId":id},"receipt":{"recipients":["support@engine-dev.kurriermail.com","alias@engine-dev.kurriermail.com","unknown@engine-dev.kurriermail.com"],"action":{"type":"S3","bucketName":p.adapter.config.arrival.bucket,"objectKey":key},"virusVerdict":{"status":virus},"spamVerdict":{"status":spam}}});
    let key = format!("{base}valid");
    upload(key.clone(), raw.clone()).await;
    let first = event("receipt-1", &key, "PASS", "FAIL");
    f.kernel.ingest_ses_receipt(first.clone()).await.unwrap();
    let row = sqlx::query(
        "SELECT * FROM engine_ingest_receipts WHERE instance_id=$1 AND receipt_id='receipt-1'",
    )
    .bind(pid)
    .fetch_one(&f.kernel.pool)
    .await
    .unwrap();
    assert_eq!(row.get::<String, _>("status"), "partial");
    let outcomes: Value = row.get("outcomes");
    assert_eq!(
        outcomes["support@engine-dev.kurriermail.com"]["emailId"],
        outcomes["alias@engine-dev.kurriermail.com"]["emailId"]
    );
    assert_eq!(
        outcomes["unknown@engine-dev.kurriermail.com"]["disposition"],
        "unknownAddress"
    );
    let eid = Uuid::parse_str(
        outcomes["support@engine-dev.kurriermail.com"]["emailId"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let stored=sqlx::query("SELECT e.blob_hash,e.keywords,f.role FROM engine_emails e JOIN engine_memberships m ON m.email_id=e.id JOIN engine_folders f ON f.id=m.folder_id WHERE e.id=$1").bind(eid).fetch_one(&f.kernel.pool).await.unwrap();
    assert_eq!(
        stored.get::<Option<String>, _>("role").as_deref(),
        Some("junk")
    );
    assert_eq!(stored.get::<Value, _>("keywords"), json!({"$junk":true}));
    assert_eq!(
        f.kernel.load_bytes(stored.get("blob_hash")).await.unwrap(),
        raw
    );
    put(
        &f.kernel,
        &f.management,
        &format!("/v1/tenants/{}/addresses/formerly-unknown", f.actor.tenant),
        json!({"accountId":f.account,"email":"unknown@engine-dev.kurriermail.com","active":true}),
    )
    .await;
    f.kernel
        .email_set(&f.actor, json!({"accountId":f.account,"destroy":[eid]}))
        .await
        .unwrap();
    f.kernel.ingest_ses_receipt(first.clone()).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM engine_emails WHERE account_id=$1")
        .bind(f.account)
        .fetch_one(&f.kernel.pool)
        .await
        .unwrap();
    assert_eq!(
        count, 0,
        "replay must not resurrect deleted mail or newly activate routes"
    );
    let outcomes_after: Value =
        sqlx::query_scalar("SELECT outcomes FROM engine_ingest_receipts WHERE id=$1")
            .bind(row.get::<Uuid, _>("id"))
            .fetch_one(&f.kernel.pool)
            .await
            .unwrap();
    assert_eq!(outcomes_after, outcomes);
    upload(key.clone(), b"Different later object version".to_vec()).await;
    f.kernel.ingest_ses_receipt(first).await.unwrap();
    let anomaly: Option<String> =
        sqlx::query_scalar("SELECT anomaly_code FROM engine_ingest_receipts WHERE id=$1")
            .bind(row.get::<Uuid, _>("id"))
            .fetch_one(&f.kernel.pool)
            .await
            .unwrap();
    assert_eq!(anomaly.as_deref(), Some("sourceConflict"));
    for (name, virus, bytes, code) in [
        ("virus", "FAIL", raw.clone(), "malwareDetected"),
        ("scan", "UNKNOWN", raw.clone(), "scanUnavailable"),
        (
            "oversize",
            "PASS",
            vec![b'x'; crate::blob::MAX_BLOB + 1],
            "objectTooLarge",
        ),
    ] {
        let key = format!("{base}{name}");
        upload(key.clone(), bytes).await;
        f.kernel
            .ingest_ses_receipt(event(name, &key, virus, "PASS"))
            .await
            .unwrap();
        let row=sqlx::query("SELECT status,error_code FROM engine_ingest_receipts WHERE instance_id=$1 AND receipt_id=$2").bind(pid).bind(name).fetch_one(&f.kernel.pool).await.unwrap();
        assert_eq!(row.get::<String, _>("status"), "quarantined");
        assert_eq!(
            row.get::<Option<String>, _>("error_code").as_deref(),
            Some(code)
        );
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM engine_emails WHERE account_id=$1")
        .bind(f.account)
        .fetch_one(&f.kernel.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    // A distinct legitimate receipt with identical MIME remains a new delivery.
    let key = format!("{base}independent");
    upload(key.clone(), raw).await;
    f.kernel
        .ingest_ses_receipt(event("receipt-independent", &key, "PASS", "PASS"))
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM engine_emails WHERE account_id=$1")
        .bind(f.account)
        .fetch_one(&f.kernel.pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    // Crash after pinning V1, before any Email commit. Replacing the latest
    // key must not success-ack a permanently pending receipt or deliver V2.
    for identity_conflict in [false, true] {
        use sha2::Digest;
        let name = if identity_conflict {
            "pending-identity-conflict"
        } else {
            "pending-version-recovery"
        };
        let key = format!("{base}{name}");
        upload(key.clone(),b"From: sender@example.invalid\r\nSubject: Pinned V1 recovery\r\n\r\nOriginal V1 bytes.\r\n".to_vec()).await;
        let original = p
            .adapter
            .s3
            .head_object()
            .bucket(&p.adapter.config.arrival.bucket)
            .key(&key)
            .expected_bucket_owner(&p.adapter.config.aws_account_id)
            .send()
            .await
            .unwrap();
        let event = event(name, &key, "PASS", "PASS");
        let bytes = serde_json::to_vec(&event).unwrap();
        let hash = format!("{:x}", sha2::Sha256::digest(&bytes));
        let event_blob = f.kernel.put_bytes(bytes).await.unwrap();
        let rid = Uuid::new_v4();
        sqlx::query("INSERT INTO engine_ingest_receipts(id,instance_id,tenant_id,receipt_id,source_bucket,source_key,source_version,source_size,event_hash,event_blob_hash,envelope,verdicts,status) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,'pending')").bind(rid).bind(pid).bind(f.actor.tenant).bind(name).bind(&p.adapter.config.arrival.bucket).bind(&key).bind(original.version_id()).bind(original.content_length()).bind(if identity_conflict {"0".repeat(64)}else{hash}).bind(event_blob).bind(event["receipt"]["recipients"].clone()).bind(json!({"virus":"PASS","spam":"PASS"})).execute(&f.kernel.pool).await.unwrap();
        upload(
            key,
            b"Different latest V2; never deliver this instead of the durable pin".to_vec(),
        )
        .await;
        f.kernel.ingest_ses_receipt(event).await.unwrap();
        let row = sqlx::query("SELECT * FROM engine_ingest_receipts WHERE id=$1")
            .bind(rid)
            .fetch_one(&f.kernel.pool)
            .await
            .unwrap();
        assert_eq!(
            row.get::<Option<String>, _>("anomaly_code").as_deref(),
            Some("sourceConflict")
        );
        assert_eq!(
            row.get::<Option<String>, _>("source_version").as_deref(),
            original.version_id()
        );
        if identity_conflict {
            assert_eq!(row.get::<String, _>("status"), "quarantined");
            assert_eq!(
                row.get::<Option<String>, _>("error_code").as_deref(),
                Some("sourceConflict")
            );
        } else {
            assert_eq!(row.get::<String, _>("status"), "imported");
            let stored = f
                .kernel
                .load_bytes(row.get::<Option<String>, _>("source_hash").unwrap())
                .await
                .unwrap();
            assert!(stored.ends_with(b"Original V1 bytes.\r\n"));
        }
    }
    f.kernel.pool.close().await;
}

impl Fixture {
    async fn receive_observed(
        &self,
        account: Uuid,
        subject: &str,
        id: &str,
        reference: Option<&str>,
    ) -> (Uuid, Uuid) {
        let raw=format!("From: sender@example.invalid\r\nSubject: {subject}\r\nMessage-ID: <{id}>\r\n{}\r\nObserved wire fixture.\r\n",reference.map(|r|format!("References: <{r}>\r\nIn-Reply-To: <{r}>\r\n")).unwrap_or_default()).into_bytes();
        let parsed = super::header_cache::Write::raw(&raw).unwrap();
        let size = raw.len() as i64;
        let hash = self.kernel.put_bytes(raw).await.unwrap();
        let inbox: Uuid = sqlx::query_scalar(
            "SELECT id FROM engine_folders WHERE account_id=$1 AND role='inbox'",
        )
        .bind(account)
        .fetch_one(&self.kernel.pool)
        .await
        .unwrap();
        let mut tx = self.kernel.pool.begin().await.unwrap();
        self.kernel
            .tenant(&mut tx, self.actor.tenant)
            .await
            .unwrap();
        self.kernel
            .bind_observed_ses_thread_keys(&mut tx, account, parsed.legacy.as_ref().unwrap())
            .await
            .unwrap();
        let eid = Uuid::new_v4();
        self.kernel
            .insert_email(
                &mut tx,
                account,
                super::compose::NewEmail {
                    id: eid,
                    thread: None,
                    hash,
                    size,
                    parsed,
                    keywords: json!({}),
                    folders: vec![inbox],
                },
            )
            .await
            .unwrap();
        let thread: Uuid = sqlx::query_scalar("SELECT thread_id FROM engine_emails WHERE id=$1")
            .bind(eid)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        (eid, thread)
    }
    async fn proven(&self, api: &str) -> (Uuid, Uuid) {
        let (id, _, _) = self.submit().await;
        let candidate = self.candidate(id).await;
        let attempt = self.kernel.claim_ses(&candidate).await.unwrap().unwrap();
        self.kernel
            .finish_ses(attempt, SendOutcome::Accepted(api.to_string()))
            .await
            .unwrap();
        (id, candidate.get("thread_id"))
    }
}
#[tokio::test]
#[ignore = "requires disposable engine_auth_test_* PostgreSQL; no AWS calls or sends"]
async fn ses_observed_thread_tokens_are_scoped_stable_and_honest_when_proof_is_late() {
    let f = Fixture::new().await;
    let api = format!("known-{}", Uuid::new_v4());
    let (_job, original) = f.proven(&api).await;
    // The synthetic test supplies a full received RFC token. Production only
    // reads such tokens; it never generates a wire ID from a provider API ID.
    let observed = format!("{api}@eu-west-1.amazonses.com");
    let (_, thread) = f
        .receive_observed(f.account, "Provider states", &observed, None)
        .await;
    assert_eq!(thread, original);
    let (_, reply) = f
        .receive_observed(
            f.account,
            "Re: Provider states",
            "reply@outside.example.invalid",
            Some(&observed),
        )
        .await;
    assert_eq!(reply, original);
    let (_, different_subject) = f
        .receive_observed(
            f.account,
            "Different subject",
            "changed@outside.example.invalid",
            Some(&observed),
        )
        .await;
    assert_ne!(different_subject, original);
    for domain in [
        "other.example.invalid",
        "eu-west-1.amazonses.com.evil.invalid",
        "us-east-1.amazonses.com",
    ] {
        let (_, thread) = f
            .receive_observed(
                f.account,
                "Provider states",
                &format!("{api}@{domain}"),
                None,
            )
            .await;
        assert_ne!(thread, original);
    }
    let (_, wrong_case) = f
        .receive_observed(
            f.account,
            "Provider states",
            &format!("{}@eu-west-1.amazonses.com", api.to_ascii_uppercase()),
            None,
        )
        .await;
    assert_ne!(wrong_case, original);
    let other = put(
        &f.kernel,
        &f.management,
        &format!("/v1/tenants/{}/accounts/other", f.actor.tenant),
        json!({"displayName":"Other account","active":true}),
    )
    .await;
    let (_, other_thread) = f
        .receive_observed(other, "Provider states", &observed, None)
        .await;
    assert_ne!(other_thread, original);
    // Two proven attempts under the same account/subject with a conflicting
    // provider ID are ambiguous, even though each individual thread is live.
    let ambiguous = format!("ambiguous-{}", Uuid::new_v4());
    let (_, a) = f.proven(&ambiguous).await;
    let (_, b) = f.proven(&ambiguous).await;
    let (_, none) = f
        .receive_observed(
            f.account,
            "Provider states",
            &format!("{ambiguous}@eu-west-1.amazonses.com"),
            None,
        )
        .await;
    assert_ne!(none, a);
    assert_ne!(none, b);
    // A deleted original cannot claim a new published message's thread.
    let dead = format!("dead-{}", Uuid::new_v4());
    let (job, dead_thread) = f.proven(&dead).await;
    let source: Uuid = f.candidate(job).await.get("email_id");
    f.kernel
        .email_set(&f.actor, json!({"accountId":f.account,"destroy":[source]}))
        .await
        .unwrap();
    let (_, new_thread) = f
        .receive_observed(
            f.account,
            "Provider states",
            &format!("{dead}@eu-west-1.amazonses.com"),
            None,
        )
        .await;
    assert_ne!(new_thread, dead_thread);
    // Receipt-before-proof publishes ordinary grouping. Late proof must not
    // overwrite that key or retrospectively reassign either published Email.
    let late = format!("late-{}", Uuid::new_v4());
    let (job, _, _) = f.submit().await;
    let candidate = f.candidate(job).await;
    let attempt = f.kernel.claim_ses(&candidate).await.unwrap().unwrap();
    let canonical: Uuid = candidate.get("thread_id");
    let wire = format!("{late}@eu-west-1.amazonses.com");
    let (early_id, early) = f
        .receive_observed(f.account, "Provider states", &wire, None)
        .await;
    assert_ne!(early, canonical);
    f.kernel
        .finish_ses(attempt, SendOutcome::Accepted(late))
        .await
        .unwrap();
    let (_, later) = f
        .receive_observed(f.account, "Provider states", &wire, None)
        .await;
    assert_eq!(later, early);
    let still: Uuid = sqlx::query_scalar("SELECT thread_id FROM engine_emails WHERE id=$1")
        .bind(early_id)
        .fetch_one(&f.kernel.pool)
        .await
        .unwrap();
    assert_eq!(still, early);
    assert_eq!(
        f.candidate(job).await.get::<Uuid, _>("thread_id"),
        canonical
    );
    f.kernel.pool.close().await;
}

#[tokio::test]
#[ignore = "requires disposable engine_auth_test_* PostgreSQL; no AWS calls or sends"]
async fn ses_subsecond_delay_and_recovery_keep_their_real_order() {
    let f = Fixture::new().await;
    let (job, _, _) = f.submit().await;
    let attempt = f
        .kernel
        .claim_ses(&f.candidate(job).await)
        .await
        .unwrap()
        .unwrap();
    f.kernel
        .finish_ses(attempt, SendOutcome::Accepted("opaque-provider-id".into()))
        .await
        .unwrap();
    let mut accepted = f.feedback(
        attempt,
        "Delivery",
        vec!["success@simulator.amazonses.com", f.sender.as_str()],
    );
    accepted["delivery"]["timestamp"] = json!("2026-12-19T01:00:00.100Z");
    f.kernel
        .ingest_ses_feedback("subsecond-accepted", accepted.clone())
        .await
        .unwrap();
    let mut delayed = accepted.clone();
    delayed["eventType"] = json!("DeliveryDelay");
    delayed["deliveryDelay"] = json!({"timestamp":"2026-12-19T01:00:00.900Z","delayedRecipients":[{"emailAddress":"success@simulator.amazonses.com"}]});
    f.kernel
        .ingest_ses_feedback("subsecond-delay", delayed)
        .await
        .unwrap();
    assert_eq!(
        delivery(&f.candidate(job).await)["status"],
        "deliveryIssue",
        "a later delay in the same second must not be rounded into resolved history"
    );
    accepted["delivery"]["timestamp"] = json!("2026-12-19T01:00:00.950Z");
    f.kernel
        .ingest_ses_feedback("subsecond-recovery", accepted.clone())
        .await
        .unwrap();
    assert_eq!(delivery(&f.candidate(job).await)["status"], "delivered");
    accepted["delivery"]["timestamp"] = json!("2026-12-19T01:00:00.050Z");
    f.kernel
        .ingest_ses_feedback("subsecond-old", accepted)
        .await
        .unwrap();
    let facts = delivery(&f.candidate(job).await);
    assert_eq!(facts["status"], "delivered");
    assert_eq!(
        facts["recipientResults"]["success@simulator.amazonses.com"]["smtpAcceptedAt"],
        "2026-12-19T01:00:00.950Z"
    );
    assert_eq!(
        facts["recipientResults"]["success@simulator.amazonses.com"]["delayedAt"],
        "2026-12-19T01:00:00.900Z"
    );
    f.kernel.pool.close().await;
}
