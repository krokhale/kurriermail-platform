//! Authenticated queue ingestion, durable receipts and monotonic provider facts.
use super::{
    compose::{NewEmail, email},
    error::{ApiError, ApiResult},
    header_cache::Write as CacheWrite,
    store::Kernel,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
use tokio::io::AsyncReadExt;
use uuid::Uuid;

fn text<'a>(value: &'a Value, key: &str) -> ApiResult<&'a str> {
    value[key]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 2048)
        .ok_or_else(ApiError::invalid)
}
fn timestamp(value: &Value) -> ApiResult<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(value.as_str().ok_or_else(ApiError::invalid)?)
        .map(|v| v.with_timezone(&chrono::Utc))
        .map_err(|_| ApiError::invalid())
}
fn strings(value: &Value) -> ApiResult<Vec<String>> {
    let values = value
        .as_array()
        .filter(|v| v.len() <= 50)
        .ok_or_else(ApiError::invalid)?;
    values
        .iter()
        .map(|v| {
            v.as_str()
                .filter(|s| !s.is_empty() && s.len() <= 254)
                .map(str::to_string)
                .ok_or_else(ApiError::invalid)
        })
        .collect()
}
fn digest(value: &Value) -> ApiResult<(String, Vec<u8>)> {
    let bytes = serde_json::to_vec(value).map_err(|_| ApiError::invalid())?;
    Ok((format!("{:x}", Sha256::digest(&bytes)), bytes))
}
fn unwrap_sns(body: &str, topic: &str) -> ApiResult<(String, Value)> {
    if body.len() > 1048576 {
        return Err(ApiError::invalid());
    }
    let wrapper: Value = serde_json::from_str(body).map_err(|_| ApiError::invalid())?;
    if wrapper["Type"] != "Notification" || wrapper["TopicArn"] != topic {
        return Err(ApiError::invalid());
    }
    let id = text(&wrapper, "MessageId")?.to_string();
    let message = wrapper["Message"]
        .as_str()
        .filter(|s| s.len() <= 262144)
        .ok_or_else(ApiError::invalid)?;
    Ok((
        id,
        serde_json::from_str(message).map_err(|_| ApiError::invalid())?,
    ))
}
fn verdict(receipt: &Value, name: &str) -> String {
    receipt[name]["status"]
        .as_str()
        .unwrap_or("UNAVAILABLE")
        .to_string()
}
fn feedback_status(results: &Value) -> (&'static str, Option<&'static str>) {
    let recipients = results.as_object().expect("validated recipient map");
    for (fact, code) in [
        ("complainedAt", "recipientComplained"),
        ("bouncedAt", "recipientBounced"),
        ("rejectedAt", "providerRejected"),
    ] {
        if recipients.values().any(|v| v[fact].is_string()) {
            return ("deliveryIssue", Some(code));
        }
    }
    if recipients.values().any(|v| {
        v["delayedAt"].as_str().is_some_and(|delay| {
            v["smtpAcceptedAt"].as_str().is_none_or(|accepted| {
                timestamp(&json!(delay)).ok() > timestamp(&json!(accepted)).ok()
            })
        })
    }) {
        return ("deliveryIssue", Some("deliveryDelayed"));
    }
    if !recipients.is_empty() && recipients.values().all(|v| v["smtpAcceptedAt"].is_string()) {
        ("delivered", None)
    } else {
        ("providerAccepted", None)
    }
}
fn record_fact(result: &mut Value, fact: &str, at: &str, code: Option<&str>) {
    if result[fact]
        .as_str()
        .is_none_or(|old| timestamp(&json!(at)).ok() > timestamp(&json!(old)).ok())
    {
        result[fact] = json!(at);
    }
    if let Some(code) = code {
        result["errorCode"] = json!(code);
    }
}
impl Kernel {
    // The SQS client authenticates the queue transport; its startup-checked policy
    // and exact SNS topic are the trust boundary. Never fetch SNS-supplied URLs.
    pub async fn poll_ses_queue(&self, feedback: bool) -> ApiResult<bool> {
        let Some(p) = &self.provider else {
            return Ok(false);
        };
        let queue = if feedback {
            &p.adapter.config.feedback
        } else {
            &p.adapter.config.inbound
        };
        let response = p
            .adapter
            .sqs
            .receive_message()
            .queue_url(&queue.queue_url)
            .max_number_of_messages(1)
            .wait_time_seconds(20)
            .visibility_timeout(120)
            .send()
            .await
            .map_err(|_| ApiError::unavailable())?;
        let Some(message) = response.messages().first() else {
            return Ok(false);
        };
        let handle = message.receipt_handle().ok_or_else(ApiError::invalid)?;
        let (sns, event) = unwrap_sns(
            message.body().ok_or_else(ApiError::invalid)?,
            &queue.topic_arn,
        )?;
        let work = async {
            if feedback {
                self.ingest_ses_feedback(&sns, event).await
            } else {
                self.ingest_ses_receipt(event).await
            }
        };
        tokio::pin!(work);
        let mut renewal = tokio::time::interval(Duration::from_secs(45));
        renewal.tick().await;
        loop {
            tokio::select! {
                result=&mut work=>{result?;break;}
                _=renewal.tick()=>{p.adapter.sqs.change_message_visibility().queue_url(&queue.queue_url).receipt_handle(handle).visibility_timeout(120).send().await.map_err(|_|ApiError::unavailable())?;}
            }
        }
        p.adapter
            .sqs
            .delete_message()
            .queue_url(&queue.queue_url)
            .receipt_handle(handle)
            .send()
            .await
            .map_err(|_| ApiError::unavailable())?;
        Ok(true)
    }
    async fn read_ses_source(
        &self,
        key: &str,
        version: &str,
        size: i64,
    ) -> ApiResult<Option<Vec<u8>>> {
        use aws_sdk_s3::error::ProvideErrorMetadata;
        let p = self.provider.as_ref().ok_or_else(ApiError::unavailable)?;
        let config = &p.adapter.config;
        let response = match p
            .adapter
            .s3
            .get_object()
            .bucket(&config.arrival.bucket)
            .key(key)
            .version_id(version)
            .expected_bucket_owner(&config.aws_account_id)
            .send()
            .await
        {
            Ok(value) => value,
            Err(error)
                if matches!(
                    error.as_service_error().and_then(|e| e.code()),
                    Some("NoSuchKey" | "NoSuchVersion")
                ) =>
            {
                return Ok(None);
            }
            Err(_) => return Err(ApiError::unavailable()),
        };
        if response.version_id() != Some(version) || response.content_length() != Some(size) {
            return Err(ApiError::conflict());
        }
        let mut bytes = Vec::new();
        response
            .body
            .into_async_read()
            .take((crate::blob::MAX_BLOB + 1) as u64)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| ApiError::unavailable())?;
        if bytes.len() <= crate::blob::MAX_BLOB && bytes.len() as i64 != size {
            return Err(ApiError::unavailable());
        }
        Ok(Some(bytes))
    }
    pub(super) async fn ingest_ses_receipt(&self, event: Value) -> ApiResult<()> {
        let p = self.provider.as_ref().ok_or_else(ApiError::unavailable)?;
        let config = &p.adapter.config;
        let receipt_id = text(&event["mail"], "messageId")?;
        let action = &event["receipt"]["action"];
        if action["type"] != "S3" || action["bucketName"] != config.arrival.bucket {
            return Err(ApiError::invalid());
        }
        let key = text(action, "objectKey")?;
        if !key.starts_with(&config.arrival.prefix) {
            return Err(ApiError::invalid());
        }
        let recipients = strings(&event["receipt"]["recipients"])?;
        if recipients.is_empty() {
            return Err(ApiError::invalid());
        }
        let recipients = recipients.into_iter().collect::<BTreeSet<_>>();
        let (event_hash, event_bytes) = digest(&event)?;
        let event_blob = self.put_bytes(event_bytes).await?;
        // A retry reads its durable pin, even when HEAD now resolves to another
        // version or a delete marker. Latest-version checks are anomaly evidence,
        // never permission to discard a still-pending pinned receipt.
        let prior=sqlx::query("SELECT source_version,source_size FROM engine_ingest_receipts WHERE instance_id=$1 AND (receipt_id=$2 OR (source_bucket=$3 AND source_key=$4))").bind(p.id).bind(receipt_id).bind(&config.arrival.bucket).bind(key).fetch_optional(&self.pool).await?;
        let head = p
            .adapter
            .s3
            .head_object()
            .bucket(&config.arrival.bucket)
            .key(key)
            .expected_bucket_owner(&config.aws_account_id)
            .send()
            .await;
        let observed = match head {
            Ok(head) => Some((
                head.version_id()
                    .filter(|v| !v.is_empty() && v.len() <= 2048 && *v != "null")
                    .ok_or_else(ApiError::unavailable)?
                    .to_string(),
                head.content_length()
                    .filter(|n| *n >= 0)
                    .ok_or_else(ApiError::unavailable)?,
            )),
            Err(_) if prior.is_some() => None,
            Err(_) => return Err(ApiError::unavailable()),
        };
        let initial_version = prior
            .as_ref()
            .and_then(|r| r.get::<Option<String>, _>("source_version"))
            .or_else(|| observed.as_ref().map(|v| v.0.clone()))
            .ok_or_else(ApiError::unavailable)?;
        let initial_size = prior
            .as_ref()
            .and_then(|r| r.get::<Option<i64>, _>("source_size"))
            .or_else(|| observed.as_ref().map(|v| v.1))
            .ok_or_else(ApiError::unavailable)?;
        let verdicts = json!({"virus":verdict(&event["receipt"],"virusVerdict"),"spam":verdict(&event["receipt"],"spamVerdict"),"spf":verdict(&event["receipt"],"spfVerdict"),"dkim":verdict(&event["receipt"],"dkimVerdict"),"dmarc":verdict(&event["receipt"],"dmarcVerdict")});
        let mut tx = self.pool.begin().await?;
        self.tenant(&mut tx, config.tenant_id).await?;
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO engine_ingest_receipts(id,instance_id,tenant_id,receipt_id,source_bucket,source_key,source_version,source_size,event_hash,event_blob_hash,envelope,verdicts,status) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,'pending') ON CONFLICT DO NOTHING")
            .bind(id).bind(p.id).bind(config.tenant_id).bind(receipt_id).bind(&config.arrival.bucket).bind(key).bind(&initial_version).bind(initial_size).bind(&event_hash).bind(event_blob).bind(json!(recipients)).bind(&verdicts).execute(&mut *tx).await?;
        let row=sqlx::query("SELECT * FROM engine_ingest_receipts WHERE instance_id=$1 AND (receipt_id=$2 OR (source_bucket=$3 AND source_key=$4)) FOR UPDATE").bind(p.id).bind(receipt_id).bind(&config.arrival.bucket).bind(key).fetch_one(&mut *tx).await?;
        let id: Uuid = row.get("id");
        if row.get::<String, _>("receipt_id") != receipt_id
            || row.get::<String, _>("source_bucket") != config.arrival.bucket
            || row.get::<String, _>("source_key") != key
            || row.get::<String, _>("event_hash") != event_hash
        {
            let pending = row.get::<String, _>("status") == "pending";
            let frozen: Value = row.get("envelope");
            let frozen = frozen
                .as_array()
                .ok_or_else(ApiError::unavailable)?
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(|s| {
                            (
                                s.to_string(),
                                json!({"disposition":"quarantined","errorCode":"sourceConflict"}),
                            )
                        })
                        .ok_or_else(ApiError::unavailable)
                })
                .collect::<ApiResult<serde_json::Map<_, _>>>()?;
            sqlx::query("UPDATE engine_ingest_receipts SET anomaly_code='sourceConflict',status=CASE WHEN $2 THEN 'quarantined' ELSE status END,error_code=CASE WHEN $2 THEN 'sourceConflict' ELSE error_code END,outcomes=CASE WHEN $2 THEN $3 ELSE outcomes END,completed_at=CASE WHEN $2 THEN now() ELSE completed_at END WHERE id=$1").bind(id).bind(pending).bind(Value::Object(frozen)).execute(&mut *tx).await?;
            tx.commit().await?;
            return Ok(());
        }
        let version = row
            .get::<Option<String>, _>("source_version")
            .ok_or_else(ApiError::unavailable)?;
        let size = row
            .get::<Option<i64>, _>("source_size")
            .ok_or_else(ApiError::unavailable)?;
        if observed
            .as_ref()
            .is_some_and(|(latest, n)| latest != &version || *n != size)
        {
            sqlx::query(
                "UPDATE engine_ingest_receipts SET anomaly_code='sourceConflict' WHERE id=$1",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        if row.get::<String, _>("status") != "pending" {
            tx.commit().await?;
            return Ok(());
        }
        tx.commit().await?;
        let mut quarantine = if size > crate::blob::MAX_BLOB as i64 {
            Some("objectTooLarge")
        } else {
            match verdicts["virus"].as_str() {
                Some("PASS") => None,
                Some("FAIL") => Some("malwareDetected"),
                _ => Some("scanUnavailable"),
            }
        };
        let mut blob = None;
        let mut metadata = None;
        if quarantine.is_none() {
            let lease = std::sync::Arc::new(
                self.object_slots
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(|_| ApiError::unavailable())?,
            );
            let bytes = self.read_ses_source(key, &version, size).await?;
            if bytes.is_none() {
                quarantine = Some("sourceMissing");
            }
            if let Some(bytes) = bytes {
                if bytes.len() > crate::blob::MAX_BLOB {
                    quarantine = Some("objectTooLarge")
                } else {
                    let for_parse = bytes.clone();
                    let parse_lease = lease.clone();
                    let parsed = tokio::task::spawn_blocking(move || {
                        let _lease = parse_lease;
                        CacheWrite::raw(&for_parse)
                    })
                    .await
                    .map_err(|_| ApiError::unavailable())?;
                    drop(lease);
                    match parsed {
                        Ok(parsed) => {
                            metadata = Some(parsed);
                            blob = Some(self.put_bytes(bytes).await?);
                        }
                        Err(_) => quarantine = Some("invalidMessage"),
                    }
                }
            }
        }
        let mut tx = self.pool.begin().await?;
        self.tenant(&mut tx, config.tenant_id).await?;
        let row = sqlx::query("SELECT * FROM engine_ingest_receipts WHERE id=$1 FOR UPDATE")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        if row.get::<String, _>("status") != "pending" {
            tx.commit().await?;
            return Ok(());
        }
        let active:bool=sqlx::query_scalar("SELECT t.active AND i.active FROM engine_tenants t JOIN engine_provider_instances i ON i.tenant_id=t.id WHERE i.id=$1").bind(p.id).fetch_one(&mut *tx).await?;
        if !active && quarantine.is_none() {
            quarantine = Some("tenantInactive")
        }
        let mut outcomes = BTreeMap::new();
        let mut copies = BTreeMap::new();
        for raw in recipients {
            let normalized = email(&raw).ok();
            let mut outcome = if let Some(code) = quarantine {
                json!({"disposition":"quarantined","errorCode":code})
            } else {
                json!({"disposition":"unknownAddress"})
            };
            if normalized.is_none() {
                outcome = json!({"disposition":"invalidRecipient"});
            } else if !config.sender_allowed(normalized.as_deref().expect("some")) {
                outcome = json!({"disposition":"outOfScopeDomain"});
            } else if quarantine.is_none() {
                let route=sqlx::query("SELECT d.account_id,d.active AS address_active,a.active AS account_active FROM engine_addresses d JOIN engine_accounts a ON a.id=d.account_id WHERE d.tenant_id=$1 AND d.email=$2").bind(config.tenant_id).bind(&normalized).fetch_optional(&mut *tx).await?;
                if let Some(route) = route {
                    if !route.get::<bool, _>("address_active") {
                        outcome = json!({"disposition":"inactiveAddress"});
                    } else if !route.get::<bool, _>("account_active") {
                        outcome = json!({"disposition":"inactiveAccount"});
                    } else {
                        let account: Uuid = route.get("account_id");
                        let eid = if let Some(eid) = copies.get(&account) {
                            *eid
                        } else {
                            let role = if verdicts["spam"] == "PASS" {
                                "inbox"
                            } else {
                                "junk"
                            };
                            let folder: Uuid = sqlx::query_scalar(
                                "SELECT id FROM engine_folders WHERE account_id=$1 AND role=$2",
                            )
                            .bind(account)
                            .bind(role)
                            .fetch_one(&mut *tx)
                            .await?;
                            let eid = Uuid::new_v4();
                            self.bind_observed_ses_thread_keys(
                                &mut tx,
                                account,
                                metadata
                                    .as_ref()
                                    .and_then(|m| m.legacy.as_ref())
                                    .ok_or_else(ApiError::unavailable)?,
                            )
                            .await?;
                            self.insert_email(
                                &mut tx,
                                account,
                                NewEmail {
                                    id: eid,
                                    thread: None,
                                    hash: blob.clone().ok_or_else(ApiError::unavailable)?,
                                    size,
                                    parsed: metadata.clone().ok_or_else(ApiError::unavailable)?,
                                    keywords: if role == "junk" {
                                        json!({"$junk":true})
                                    } else {
                                        json!({})
                                    },
                                    folders: vec![folder],
                                },
                            )
                            .await?;
                            sqlx::query("INSERT INTO engine_ingest_deliveries(receipt_id,tenant_id,account_id,email_id) VALUES($1,$2,$3,$4)").bind(id).bind(config.tenant_id).bind(account).bind(eid).execute(&mut *tx).await?;
                            copies.insert(account, eid);
                            eid
                        };
                        outcome =
                            json!({"disposition":"delivered","accountId":account,"emailId":eid});
                    }
                }
            }
            outcomes.insert(raw, outcome);
        }
        let status = if copies.is_empty() {
            "quarantined"
        } else if outcomes.values().all(|v| v["disposition"] == "delivered") {
            "imported"
        } else {
            "partial"
        };
        sqlx::query("UPDATE engine_ingest_receipts SET status=$1,error_code=$2,source_hash=$3,outcomes=$4,completed_at=now() WHERE id=$5").bind(status).bind(quarantine.or(if status!="imported"{Some("receiptUnroutable")}else{None})).bind(blob).bind(json!(outcomes)).bind(id).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO engine_audit(id,application,tenant_id,actor_subject,action,resource_id) VALUES($1,$2,$3,'urn:kurriermail:provider:ses','provider.receipt.commit',$4)").bind(Uuid::new_v4()).bind(&self.application).bind(config.tenant_id).bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    pub(super) async fn ingest_ses_feedback(&self, sns: &str, event: Value) -> ApiResult<()> {
        let p = self.provider.as_ref().ok_or_else(ApiError::unavailable)?;
        let config = &p.adapter.config;
        let kind = text(&event, "eventType")?;
        if !matches!(
            kind,
            "Send"
                | "Delivery"
                | "Bounce"
                | "Complaint"
                | "Reject"
                | "DeliveryDelay"
                | "Rendering Failure"
        ) {
            return Err(ApiError::invalid());
        }
        let mail = &event["mail"];
        let message_id = text(mail, "messageId")?;
        if mail["sendingAccountId"] != config.aws_account_id
            || mail["tags"]["ses:configuration-set"]
                .as_array()
                .is_none_or(|a| a != &vec![json!(config.configuration_set)])
        {
            return Err(ApiError::invalid());
        }
        let source = email(text(mail, "source")?)?;
        if !config.sender_allowed(&source) {
            return Err(ApiError::invalid());
        }
        let mut destinations = BTreeSet::new();
        for raw in strings(&mail["destination"])? {
            destinations.insert(email(&raw)?);
        }
        let tagged = mail["tags"]["engine-attempt"]
            .as_array()
            .and_then(|a| if a.len() == 1 { a[0].as_str() } else { None })
            .and_then(|s| Uuid::parse_str(s).ok());
        let event_part = match kind {
            "Delivery" => "delivery",
            "Bounce" => "bounce",
            "Complaint" => "complaint",
            "Reject" => "reject",
            "DeliveryDelay" => "deliveryDelay",
            _ => "mail",
        };
        let at = timestamp(
            event[event_part]
                .get("timestamp")
                .unwrap_or(&mail["timestamp"]),
        )?;
        let stamp = at.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
        let mut recipients = match kind {
            "Delivery" => strings(&event["delivery"]["recipients"])?,
            "Bounce" | "Complaint" | "DeliveryDelay" => {
                let (part, field) = match kind {
                    "Bounce" => ("bounce", "bouncedRecipients"),
                    "Complaint" => ("complaint", "complainedRecipients"),
                    _ => ("deliveryDelay", "delayedRecipients"),
                };
                let list = event[part][field]
                    .as_array()
                    .filter(|v| v.len() <= 50)
                    .ok_or_else(ApiError::invalid)?;
                list.iter()
                    .map(|v| text(v, "emailAddress").map(str::to_string))
                    .collect::<ApiResult<Vec<_>>>()?
            }
            "Reject" | "Rendering Failure" => destinations.iter().cloned().collect(),
            _ => Vec::new(),
        };
        let (hash, bytes) = digest(&event)?;
        let blob = self.put_bytes(bytes).await?;
        let mut tx = self.pool.begin().await?;
        self.tenant(&mut tx, config.tenant_id).await?;
        let existing=sqlx::query("SELECT status FROM engine_provider_feedback WHERE instance_id=$1 AND event_hash=$2 FOR UPDATE").bind(p.id).bind(&hash).fetch_optional(&mut *tx).await?;
        if existing
            .as_ref()
            .is_some_and(|r| r.get::<String, _>("status") != "orphan")
        {
            tx.commit().await?;
            return Ok(());
        }
        let attempt=sqlx::query("SELECT * FROM engine_provider_attempts WHERE instance_id=$1 AND (($2::uuid IS NOT NULL AND id=$2) OR ($2 IS NULL AND provider_message_id=$3)) ORDER BY created_at LIMIT 1 FOR UPDATE").bind(p.id).bind(tagged).bind(message_id).fetch_optional(&mut *tx).await?;
        let mut conflict = false;
        let mut outcomes = BTreeMap::new();
        let mut aid = None;
        if let Some(attempt) = attempt {
            let attempt_id: Uuid = attempt.get("id");
            aid = Some(attempt_id);
            let row = sqlx::query("SELECT * FROM engine_submissions WHERE id=$1 FOR UPDATE")
                .bind(attempt.get::<Uuid, _>("submission_id"))
                .fetch_one(&mut *tx)
                .await?;
            let envelope: Value = row.get("envelope");
            let accepted = envelope["rcptTo"]
                .as_array()
                .ok_or_else(ApiError::unavailable)?
                .iter()
                .filter_map(|v| v["email"].as_str().map(str::to_string))
                .collect::<BTreeSet<_>>();
            if envelope["mailFrom"]["email"] != source
                || destinations != accepted
                || attempt
                    .get::<Option<String>, _>("provider_message_id")
                    .is_some_and(|known| known != message_id)
            {
                conflict = true;
            } else {
                let mut results: Value = row.get("recipient_results");
                let (fact, code) = match kind {
                    "Delivery" => ("smtpAcceptedAt", None),
                    "Bounce" => ("bouncedAt", Some("recipientBounced")),
                    "Complaint" => ("complainedAt", Some("recipientComplained")),
                    "DeliveryDelay" => ("delayedAt", Some("deliveryDelayed")),
                    "Reject" | "Rendering Failure" => ("rejectedAt", Some("providerRejected")),
                    _ => ("", None),
                };
                for recipient in recipients.drain(..) {
                    let normalized = email(&recipient).ok();
                    if let Some(recipient) = normalized.filter(|s| accepted.contains(s)) {
                        if !fact.is_empty() {
                            record_fact(&mut results[&recipient], fact, &stamp, code);
                            outcomes.insert(recipient, json!({"fact":fact,"timestamp":stamp}));
                        }
                    } else {
                        conflict = true;
                    }
                }
                for result in results
                    .as_object_mut()
                    .ok_or_else(ApiError::unavailable)?
                    .values_mut()
                {
                    result["errorCode"] = if result["complainedAt"].is_string() {
                        json!("recipientComplained")
                    } else if result["bouncedAt"].is_string() {
                        json!("recipientBounced")
                    } else if result["rejectedAt"].is_string() {
                        json!("providerRejected")
                    } else if result["delayedAt"].is_string() {
                        json!("deliveryDelayed")
                    } else {
                        Value::Null
                    };
                }
                sqlx::query("UPDATE engine_provider_attempts SET status='accepted',provider_message_id=$1,error_code=NULL,completed_at=COALESCE(completed_at,now()) WHERE id=$2").bind(message_id).bind(attempt_id).execute(&mut *tx).await?;
                sqlx::query("UPDATE engine_submissions SET provider_message_id=$1,provider_accepted_at=COALESCE(provider_accepted_at,$2),recipient_results=$3 WHERE id=$4").bind(message_id).bind(at).bind(&results).bind(row.get::<Uuid,_>("id")).execute(&mut *tx).await?;
                let (mut status, mut code) = feedback_status(&results);
                // A redacted complaint cannot identify a recipient; retain the
                // global issue and conflict rather than fabricate recipient facts.
                if kind == "Complaint" && outcomes.is_empty() {
                    conflict = true;
                    status = "deliveryIssue";
                    code = Some("recipientComplained");
                }
                if row.get::<String, _>("status") == "deliveryIssue"
                    && row.get::<Option<String>, _>("error_code").as_deref()
                        == Some("recipientComplained")
                {
                    status = "deliveryIssue";
                    code = Some("recipientComplained");
                }
                self.provider_update(&mut tx, &row, status, code).await?;
                // This field is documented as SES-assigned. Never infer it from
                // API IDs or use mail.headers (which carries the original input).
                if let Some(raw) = mail["commonHeaders"]["messageId"].as_str() {
                    let wire = raw
                        .strip_prefix('<')
                        .and_then(|v| v.strip_suffix('>'))
                        .unwrap_or(raw);
                    if super::threads::valid_message_id(wire) {
                        let namespace: Option<String> = sqlx::query_scalar(
                            "SELECT COALESCE(header_operational_facts,engine_header_operational_facts_v1(parsed))->>'subjectHash' FROM engine_emails WHERE id=$1 AND account_id=$2",
                        )
                        .bind(row.get::<Uuid, _>("email_id"))
                        .bind(row.get::<Uuid, _>("account_id"))
                        .fetch_optional(&mut *tx)
                        .await?;
                        if let Some(namespace) = namespace {
                            self.bind_observed_ses_tokens(
                                &mut tx,
                                row.get("account_id"),
                                &json!({"messageId":[wire]}),
                                &namespace,
                            )
                            .await?;
                        }
                    }
                }
            }
        }
        let state = if conflict {
            "conflicting"
        } else if aid.is_some() {
            "processed"
        } else {
            "orphan"
        };
        sqlx::query("INSERT INTO engine_provider_feedback(id,instance_id,tenant_id,event_hash,sns_message_id,provider_message_id,attempt_id,event_type,event_time,outcomes,status,event_blob_hash) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) ON CONFLICT(instance_id,event_hash) DO UPDATE SET attempt_id=excluded.attempt_id,outcomes=excluded.outcomes,status=excluded.status")
            .bind(Uuid::new_v4()).bind(p.id).bind(config.tenant_id).bind(hash).bind(sns).bind(message_id).bind(aid).bind(kind).bind(at).bind(json!(outcomes)).bind(state).bind(blob).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn reconcile_ses_feedback_one(&self) -> ApiResult<bool> {
        let Some(p) = &self.provider else {
            return Ok(false);
        };
        let orphan=sqlx::query("SELECT f.event_blob_hash,f.sns_message_id FROM engine_provider_feedback f WHERE f.instance_id=$1 AND f.status='orphan' AND EXISTS(SELECT 1 FROM engine_provider_attempts a WHERE a.instance_id=f.instance_id AND a.provider_message_id=f.provider_message_id) ORDER BY f.created_at LIMIT 1").bind(p.id).fetch_optional(&self.pool).await?;
        let Some(orphan) = orphan else {
            return Ok(false);
        };
        let bytes = self.load_bytes(orphan.get("event_blob_hash")).await?;
        self.ingest_ses_feedback(
            orphan.get("sns_message_id"),
            serde_json::from_slice(&bytes).map_err(|_| ApiError::unavailable())?,
        )
        .await?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrapper_requires_exact_configured_topic_and_never_follows_urls() {
        let topic = "arn:aws:sns:eu-west-1:000000000000:test";
        let event = json!({"Type":"Notification","TopicArn":topic,"MessageId":"opaque","Message":"{\"eventType\":\"Send\"}","SigningCertURL":"https://invalid.invalid/never-fetch"});
        assert!(unwrap_sns(&event.to_string(), topic).is_ok());
        assert!(unwrap_sns(&event.to_string(), "different").is_err());
        let mut invalid = event;
        invalid["Type"] = json!("SubscriptionConfirmation");
        assert!(unwrap_sns(&invalid.to_string(), topic).is_err());
    }
    #[test]
    fn recipient_facts_keep_late_negative_and_ignore_earlier_delay_after_acceptance() {
        let mut results = super::super::provider::empty_results(
            ["a@example.invalid".into(), "b@example.invalid".into()].into_iter(),
        );
        record_fact(
            &mut results["a@example.invalid"],
            "smtpAcceptedAt",
            "2026-12-19T01:00:00Z",
            None,
        );
        assert_eq!(feedback_status(&results), ("providerAccepted", None));
        record_fact(
            &mut results["b@example.invalid"],
            "delayedAt",
            "2026-12-19T00:00:00Z",
            Some("deliveryDelayed"),
        );
        assert_eq!(
            feedback_status(&results),
            ("deliveryIssue", Some("deliveryDelayed"))
        );
        record_fact(
            &mut results["b@example.invalid"],
            "smtpAcceptedAt",
            "2026-12-19T01:00:00Z",
            None,
        );
        assert_eq!(feedback_status(&results), ("delivered", None));
        record_fact(
            &mut results["a@example.invalid"],
            "bouncedAt",
            "2026-12-19T02:00:00Z",
            Some("recipientBounced"),
        );
        assert_eq!(
            feedback_status(&results),
            ("deliveryIssue", Some("recipientBounced"))
        );
        assert!(results["a@example.invalid"]["smtpAcceptedAt"].is_string());
        let mut recovery =
            super::super::provider::empty_results(["a@example.invalid".into()].into_iter());
        record_fact(
            &mut recovery["a@example.invalid"],
            "smtpAcceptedAt",
            "2026-12-19T01:00:00Z",
            None,
        );
        record_fact(
            &mut recovery["a@example.invalid"],
            "delayedAt",
            "2026-12-19T02:00:00Z",
            Some("deliveryDelayed"),
        );
        assert_eq!(
            feedback_status(&recovery),
            ("deliveryIssue", Some("deliveryDelayed"))
        );
        record_fact(
            &mut recovery["a@example.invalid"],
            "smtpAcceptedAt",
            "2026-12-19T04:00:00+01:00",
            None,
        );
        assert_eq!(feedback_status(&recovery), ("delivered", None));
        record_fact(
            &mut recovery["a@example.invalid"],
            "delayedAt",
            "2026-12-19T04:00:00Z",
            Some("deliveryDelayed"),
        );
        record_fact(
            &mut recovery["a@example.invalid"],
            "delayedAt",
            "2026-12-19T00:00:00Z",
            Some("deliveryDelayed"),
        );
        assert_eq!(
            feedback_status(&recovery),
            ("deliveryIssue", Some("deliveryDelayed"))
        );
    }
}
