use super::{
    compose::{Intent, NewEmail, Tx, email},
    error::{ApiError, ApiResult},
    header_cache::Write as CacheWrite,
    mail::{current, decode_state, state},
    models,
    store::{Actor, Kernel},
};
use mailparse::MailHeaderMap;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Set {
    account_id: Uuid,
    kurrier_client_mutation_id: Uuid,
    if_in_state: Option<String>,
    create: BTreeMap<String, Submission>,
    on_success_update_email: Option<BTreeMap<String, Value>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Submission {
    email_id: Uuid,
    identity_id: Uuid,
    envelope: Option<Envelope>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Envelope {
    mail_from: EnvelopeAddress,
    rcpt_to: Vec<EnvelopeAddress>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnvelopeAddress {
    email: String,
}
fn invalid_email() -> ApiError {
    ApiError {
        status: 400,
        code: "invalidEmail",
    }
}
fn header_addresses(raw: &[u8], sender: &str) -> ApiResult<Vec<String>> {
    let mail = crate::mime::parse_multipart_tree(raw).map_err(|_| invalid_email())?;
    if mail.headers.get_all_values("From").len() != 1
        || mail.headers.get_all_values("Date").len() != 1
        || mail.headers.get_all_values("Message-ID").len() != 1
        || mail
            .headers
            .iter()
            .any(|h| h.get_key_ref().to_ascii_lowercase().starts_with("resent-"))
    {
        return Err(invalid_email());
    }
    if mailparse::dateparse(
        &mail
            .headers
            .get_first_value("Date")
            .ok_or_else(invalid_email)?,
    )
    .is_err()
    {
        return Err(invalid_email());
    }
    let parse = |header: &str| -> ApiResult<Vec<String>> {
        let mut found = Vec::new();
        for text in mail.headers.get_all_values(header) {
            for addr in mailparse::addrparse(&text)
                .map_err(|_| invalid_email())?
                .iter()
            {
                match addr {
                    mailparse::MailAddr::Single(a) => {
                        found.push(email(&a.addr).map_err(|_| invalid_email())?)
                    }
                    mailparse::MailAddr::Group(g) => {
                        for a in &g.addrs {
                            found.push(email(&a.addr).map_err(|_| invalid_email())?);
                        }
                    }
                }
            }
        }
        Ok(found)
    };
    if parse("From")? != [sender.to_owned()] {
        return Err(ApiError {
            status: 403,
            code: "forbiddenFrom",
        });
    }
    let actual_sender = parse("Sender")?;
    if !actual_sender.is_empty() && actual_sender != [sender.to_owned()] {
        return Err(ApiError {
            status: 403,
            code: "forbiddenFrom",
        });
    }
    let mut recipients = parse("To")?;
    recipients.extend(parse("Cc")?);
    recipients.extend(parse("Bcc")?);
    Ok(recipients)
}
fn without_bcc(raw: &[u8]) -> ApiResult<Vec<u8>> {
    let split = raw
        .windows(4)
        .position(|v| v == b"\r\n\r\n")
        .ok_or_else(invalid_email)?;
    let mut out = Vec::new();
    let mut skip = false;
    for line in raw[..split + 2].split_inclusive(|b| *b == b'\n') {
        if !matches!(line.first(), Some(b' ' | b'\t')) {
            let name = line.split(|b| *b == b':').next().unwrap_or_default();
            skip = name.eq_ignore_ascii_case(b"Bcc") || name.eq_ignore_ascii_case(b"Resent-Bcc");
        }
        if !skip {
            out.extend_from_slice(line);
        }
    }
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(&raw[split + 4..]);
    Ok(out)
}
fn job(row: &PgRow) -> Value {
    let status: String = row.get("status");
    json!({"id":row.get::<Uuid,_>("id"),"emailId":row.get::<Uuid,_>("email_id"),"threadId":row.get::<Uuid,_>("thread_id"),"identityId":row.get::<Uuid,_>("identity_id"),"envelope":row.get::<Value,_>("envelope"),"sendAt":row.get::<chrono::DateTime<chrono::Utc>,_>("created_at").to_rfc3339_opts(chrono::SecondsFormat::Secs,true),"undoStatus":if status=="queued"{"pending"}else{"final"},"deliveryStatus":null,"dsnBlobIds":[],"mdnBlobIds":[],"kurrierDelivery":super::provider::delivery(row)})
}
impl Kernel {
    pub(super) async fn submission_get(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Get {
            account_id: Uuid,
            ids: Option<Vec<Uuid>>,
            properties: Option<Vec<String>>,
        }
        let args: Get = models::input(&args)?;
        let fields = [
            "id",
            "emailId",
            "threadId",
            "identityId",
            "envelope",
            "sendAt",
            "undoStatus",
            "deliveryStatus",
            "dsnBlobIds",
            "mdnBlobIds",
            "kurrierDelivery",
        ];
        if args.ids.as_ref().is_some_and(|v| v.len() > 100)
            || args
                .properties
                .as_ref()
                .is_some_and(|v| v.iter().any(|s| !fields.contains(&s.as_str())))
        {
            return Err(ApiError::invalid());
        }
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, args.account_id, false)
            .await?;
        let rows=sqlx::query("SELECT * FROM engine_submissions WHERE account_id=$1 AND ($2::uuid[] IS NULL OR id=ANY($2)) ORDER BY created_at DESC,id LIMIT 101").bind(args.account_id).bind(&args.ids).fetch_all(&mut *tx).await?;
        if rows.len() > 100 {
            return Err(ApiError {
                status: 400,
                code: "tooManyObjects",
            });
        }
        let found = rows
            .iter()
            .map(|r| r.get::<Uuid, _>("id"))
            .collect::<BTreeSet<_>>();
        let mut list = rows.iter().map(job).collect::<Vec<_>>();
        if let Some(fields) = args.properties {
            for value in &mut list {
                value
                    .as_object_mut()
                    .expect("object")
                    .retain(|k, _| k == "id" || fields.contains(k));
            }
        }
        let not_found = args
            .ids
            .unwrap_or_default()
            .into_iter()
            .filter(|id| !found.contains(id))
            .collect::<Vec<_>>();
        let n = current(&mut tx, args.account_id, "EmailSubmission").await?;
        tx.commit().await?;
        Ok(
            json!({"accountId":args.account_id,"state":state(args.account_id,"EmailSubmission",n),"list":list,"notFound":not_found}),
        )
    }
    pub(super) async fn submission_set(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        let result = self.try_submission_set(actor, args.clone()).await;
        let error = match result {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        if !matches!(
            error.code,
            "invalidEmail"
                | "invalidRecipients"
                | "noRecipients"
                | "tooManyRecipients"
                | "forbiddenFrom"
                | "forbiddenMailFrom"
                | "tooLarge"
                | "notFound"
        ) {
            return Err(error);
        }
        let request: Set = models::input(&args)?;
        if request.create.len() != 1 {
            return Err(error);
        }
        let creation = request.create.keys().next().expect("one create");
        let mut tx = self.pool.begin().await?;
        self.lock_account(&mut tx, actor, request.account_id, true)
            .await?;
        let current = current(&mut tx, request.account_id, "EmailSubmission").await?;
        let mut rejected =
            json!({"type":if error.code=="notFound"{"invalidProperties"}else{error.code}});
        if error.code == "tooLarge" {
            rejected["maxSize"] = json!(crate::blob::MAX_BLOB);
        }
        if error.code == "tooManyRecipients" {
            rejected["maxRecipients"] = json!(50);
        }
        if error.code == "invalidRecipients" {
            rejected["description"] =
                json!("Recipient is not permitted by the configured transport");
        }
        tx.commit().await?;
        Ok(
            json!({"submission":{"accountId":request.account_id,"oldState":state(request.account_id,"EmailSubmission",current),"newState":state(request.account_id,"EmailSubmission",current),"created":{},"notCreated":{creation:rejected},"updated":{},"notUpdated":{},"destroyed":[],"notDestroyed":{}},"implicitEmail":null}),
        )
    }
    async fn try_submission_set(&self, actor: &Actor, args: Value) -> ApiResult<Value> {
        let request: Set = models::input(&args)?;
        if request.create.len() != 1 {
            return Err(ApiError::invalid());
        }
        let intent = Intent::new(
            request.account_id,
            request.kurrier_client_mutation_id,
            "EmailSubmission/set",
            &args,
        )?;
        let mut tx = self.pool.begin().await?;
        if let Some(result) = self.replay_mail(&mut tx, actor, &intent).await? {
            tx.commit().await?;
            return Ok(result);
        }
        let (creation, item) = request.create.into_iter().next().expect("one submission");
        models::text(&creation, 128)?;
        let sender = self
            .send_identity(&mut tx, actor, request.account_id, item.identity_id)
            .await?;
        let provider_id = self.submission_provider(&mut tx, actor.tenant).await?;
        if provider_id.is_some()
            && self
                .provider
                .as_ref()
                .is_none_or(|p| !p.adapter.config.sender_allowed(&sender))
        {
            return Err(ApiError {
                status: 403,
                code: "forbiddenFrom",
            });
        }
        let source = sqlx::query(
            "SELECT blob_hash,thread_id FROM engine_emails WHERE id=$1 AND account_id=$2",
        )
        .bind(item.email_id)
        .bind(request.account_id)
        .fetch_one(&mut *tx)
        .await?;
        let source_hash: String = source.get("blob_hash");
        let thread: Uuid = source.get("thread_id");
        let drafts: Uuid = sqlx::query_scalar(
            "SELECT id FROM engine_folders WHERE account_id=$1 AND role='drafts'",
        )
        .bind(request.account_id)
        .fetch_one(&mut *tx)
        .await?;
        let sent: Uuid =
            sqlx::query_scalar("SELECT id FROM engine_folders WHERE account_id=$1 AND role='sent'")
                .bind(request.account_id)
                .fetch_one(&mut *tx)
                .await?;
        let patch = if let Some(mut patches) = request.on_success_update_email {
            let expected = json!({format!("mailboxIds/{drafts}"):null,format!("mailboxIds/{sent}"):true,"keywords/$draft":null});
            let patch = patches
                .remove(&format!("#{creation}"))
                .ok_or_else(ApiError::invalid)?;
            if !patches.is_empty() || patch != expected {
                return Err(ApiError::invalid());
            }
            Some(patch)
        } else {
            None
        };
        tx.commit().await?;
        let raw = self.load_bytes(source_hash.clone()).await?;
        let permit = self
            .object_slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ApiError::unavailable())?;
        let from = sender.clone();
        let (wire, derived) = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let derived = header_addresses(&raw, &from)?;
            Ok::<_, ApiError>((without_bcc(&raw)?, derived))
        })
        .await
        .map_err(|_| ApiError::unavailable())??;
        let recipients = if let Some(envelope) = item.envelope {
            if email(&envelope.mail_from.email)? != sender {
                return Err(ApiError {
                    status: 403,
                    code: "forbiddenMailFrom",
                });
            }
            envelope
                .rcpt_to
                .into_iter()
                .map(|a| email(&a.email))
                .collect::<ApiResult<Vec<_>>>()?
        } else {
            derived
        };
        if recipients.is_empty() {
            return Err(ApiError {
                status: 400,
                code: "noRecipients",
            });
        }
        if recipients.len() > 50 {
            return Err(ApiError {
                status: 400,
                code: "tooManyRecipients",
            });
        }
        let recipients = recipients.into_iter().collect::<BTreeSet<_>>();
        let envelope = json!({"mailFrom":{"email":sender},"rcptTo":recipients.iter().map(|email|json!({"email":email})).collect::<Vec<_>>()});
        let delivery_hash = self.put_bytes(wire).await?;
        let mut tx = self.pool.begin().await?;
        if let Some(result) = self.replay_mail(&mut tx, actor, &intent).await? {
            tx.commit().await?;
            return Ok(result);
        }
        let old = current(&mut tx, request.account_id, "EmailSubmission").await?;
        if request.if_in_state.is_some_and(|s| {
            decode_state(&s, request.account_id, "EmailSubmission").ok() != Some(old)
        }) {
            return Err(ApiError {
                status: 409,
                code: "stateMismatch",
            });
        }
        if self
            .send_identity(&mut tx, actor, request.account_id, item.identity_id)
            .await?
            != sender
        {
            return Err(ApiError::conflict());
        }
        let actual: String =
            sqlx::query_scalar("SELECT blob_hash FROM engine_emails WHERE id=$1 AND account_id=$2")
                .bind(item.email_id)
                .bind(request.account_id)
                .fetch_one(&mut *tx)
                .await?;
        if actual != source_hash {
            return Err(ApiError::conflict());
        }
        if self.submission_provider(&mut tx, actor.tenant).await? != provider_id {
            return Err(ApiError::conflict());
        }
        let mut routes = Vec::new();
        for recipient in &recipients {
            if provider_id.is_some() {
                if self
                    .provider
                    .as_ref()
                    .is_none_or(|p| !p.adapter.config.recipient_allowed(recipient))
                {
                    return Err(ApiError {
                        status: 400,
                        code: "invalidRecipients",
                    });
                }
                continue;
            }
            let row=sqlx::query("SELECT d.id,d.account_id FROM engine_addresses d JOIN engine_accounts a ON a.id=d.account_id WHERE d.email=$1 AND d.tenant_id=$2 AND d.active AND a.active").bind(recipient).bind(actor.tenant).fetch_optional(&mut *tx).await?.ok_or(ApiError{status:400,code:"invalidRecipients"})?;
            routes.push((
                recipient.clone(),
                row.get::<Uuid, _>("id"),
                row.get::<Uuid, _>("account_id"),
            ));
        }
        let id = Uuid::new_v4();
        let recipient_results = if provider_id.is_some() {
            super::provider::empty_results(recipients.into_iter())
        } else {
            json!({})
        };
        sqlx::query("INSERT INTO engine_submissions(id,account_id,tenant_id,principal_id,identity_id,email_id,thread_id,source_hash,delivery_hash,envelope,transport,provider_instance_id,recipient_results) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)").bind(id).bind(request.account_id).bind(actor.tenant).bind(actor.principal).bind(item.identity_id).bind(item.email_id).bind(thread).bind(source_hash).bind(delivery_hash).bind(envelope).bind(if provider_id.is_some(){"ses"}else{"internal"}).bind(provider_id).bind(recipient_results).execute(&mut *tx).await?;
        for (recipient, address, account) in routes {
            sqlx::query("INSERT INTO engine_submission_recipients(submission_id,tenant_id,account_id,address_id,email) VALUES($1,$2,$3,$4,$5)").bind(id).bind(actor.tenant).bind(account).bind(address).bind(recipient).execute(&mut *tx).await?;
        }
        Self::changes(
            &mut tx,
            request.account_id,
            &[("EmailSubmission", id, "created")],
        )
        .await?;
        let implicit = if let Some(patch) = patch {
            let before = current(&mut tx, request.account_id, "Email").await?;
            self.patch_email(&mut tx, actor, request.account_id, item.email_id, patch)
                .await?;
            let after = current(&mut tx, request.account_id, "Email").await?;
            Some(
                json!({"accountId":request.account_id,"oldState":state(request.account_id,"Email",before),"newState":state(request.account_id,"Email",after),"updated":{item.email_id.to_string():null},"notUpdated":{}}),
            )
        } else {
            None
        };
        self.record_mail_audit(&mut tx, actor, "submission.accept", id)
            .await?;
        let after = current(&mut tx, request.account_id, "EmailSubmission").await?;
        let accepted = sqlx::query("SELECT * FROM engine_submissions WHERE id=$1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        let result = json!({"submission":{"accountId":request.account_id,"oldState":state(request.account_id,"EmailSubmission",old),"newState":state(request.account_id,"EmailSubmission",after),"created":{creation:{"id":id,"undoStatus":"pending","kurrierDelivery":super::provider::delivery(&accepted)}},"notCreated":{},"updated":{},"notUpdated":{},"destroyed":[],"notDestroyed":{}},"implicitEmail":implicit});
        self.finish_mail(&mut tx, actor, &intent, &result).await?;
        tx.commit().await?;
        Ok(result)
    }
    async fn complete_internal(
        &self,
        tx: &mut Tx<'_>,
        actor: &Actor,
        id: Uuid,
        account: Uuid,
        error: Option<&str>,
    ) -> ApiResult<()> {
        sqlx::query("UPDATE engine_submissions SET status=$1,error_code=$2,attempts=attempts+1,completed_at=now() WHERE id=$3").bind(if error.is_some(){"failed"}else{"delivered"}).bind(error).bind(id).execute(&mut **tx).await?;
        Self::changes(tx, account, &[("EmailSubmission", id, "updated")]).await?;
        self.record_mail_audit(
            tx,
            actor,
            if error.is_some() {
                "submission.internal.fail"
            } else {
                "submission.internal.deliver"
            },
            id,
        )
        .await
    }
    async fn deliver_internal(&self, candidate: &PgRow) -> ApiResult<bool> {
        let id: Uuid = candidate.get("id");
        let account: Uuid = candidate.get("account_id");
        let actor = Actor {
            tenant: candidate.get("tenant_id"),
            principal: candidate.get("principal_id"),
            subject: candidate.get("auth_subject"),
        };
        let bytes = self.load_bytes(candidate.get("delivery_hash")).await?;
        let size = bytes.len() as i64;
        let permit = self
            .object_slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ApiError::unavailable())?;
        let parsed = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            CacheWrite::raw(&bytes)
        })
        .await
        .map_err(|_| ApiError::unavailable())??;
        let mut tx = self.pool.begin().await?;
        self.tenant(&mut tx, actor.tenant).await?;
        let claimed=sqlx::query("SELECT id FROM engine_submissions WHERE id=$1 AND status='queued' AND next_attempt_at<=now() FOR UPDATE SKIP LOCKED").bind(id).fetch_optional(&mut *tx).await?;
        if claimed.is_none() {
            tx.commit().await?;
            return Ok(false);
        }
        let rights = self.lock_account(&mut tx, &actor, account, true).await;
        if let Err(error) = rights {
            if error.status >= 500 {
                return Err(error);
            }
            self.complete_internal(&mut tx, &actor, id, account, Some("permissionRevoked"))
                .await?;
            tx.commit().await?;
            return Ok(true);
        }
        let envelope: Value = candidate.get("envelope");
        let expected_sender = envelope["mailFrom"]["email"]
            .as_str()
            .ok_or_else(ApiError::unavailable)?;
        let authorized = match self
            .send_identity(&mut tx, &actor, account, candidate.get("identity_id"))
            .await
        {
            Ok(current) => current == expected_sender,
            Err(error) if error.status < 500 => false,
            Err(error) => return Err(error),
        };
        if !authorized {
            self.complete_internal(&mut tx, &actor, id, account, Some("permissionRevoked"))
                .await?;
            tx.commit().await?;
            return Ok(true);
        }
        let recipients=sqlx::query("SELECT r.account_id,r.email,d.active AS address_active,a.active AS account_active,d.email AS current_email FROM engine_submission_recipients r JOIN engine_addresses d ON d.id=r.address_id JOIN engine_accounts a ON a.id=r.account_id WHERE r.submission_id=$1 ORDER BY r.account_id,r.email").bind(id).fetch_all(&mut *tx).await?;
        if recipients.is_empty()
            || recipients.iter().any(|r| {
                !r.get::<bool, _>("address_active")
                    || !r.get::<bool, _>("account_active")
                    || r.get::<String, _>("email") != r.get::<String, _>("current_email")
            })
        {
            self.complete_internal(&mut tx, &actor, id, account, Some("recipientUnavailable"))
                .await?;
            tx.commit().await?;
            return Ok(true);
        }
        let targets = recipients
            .iter()
            .map(|r| r.get::<Uuid, _>("account_id"))
            .collect::<BTreeSet<_>>();
        for target in targets {
            let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM engine_submission_deliveries WHERE submission_id=$1 AND account_id=$2)").bind(id).bind(target).fetch_one(&mut *tx).await?;
            if exists {
                continue;
            }
            let inbox: Uuid = sqlx::query_scalar(
                "SELECT id FROM engine_folders WHERE account_id=$1 AND role='inbox'",
            )
            .bind(target)
            .fetch_one(&mut *tx)
            .await?;
            let email_id = Uuid::new_v4();
            self.insert_email(
                &mut tx,
                target,
                NewEmail {
                    id: email_id,
                    thread: None,
                    hash: candidate.get("delivery_hash"),
                    size,
                    parsed: parsed.clone(),
                    keywords: json!({}),
                    folders: vec![inbox],
                },
            )
            .await?;
            sqlx::query("INSERT INTO engine_submission_deliveries(submission_id,account_id,email_id) VALUES($1,$2,$3)").bind(id).bind(target).bind(email_id).execute(&mut *tx).await?;
        }
        self.complete_internal(&mut tx, &actor, id, account, None)
            .await?;
        tx.commit().await?;
        Ok(true)
    }
    pub async fn dispatch_internal_one(&self) -> ApiResult<bool> {
        let candidate=sqlx::query("SELECT s.*,p.auth_subject FROM engine_submissions s JOIN engine_tenants t ON t.id=s.tenant_id JOIN engine_principals p ON p.id=s.principal_id WHERE t.application=$1 AND s.transport='internal' AND s.status='queued' AND s.next_attempt_at<=now() ORDER BY s.next_attempt_at,s.id LIMIT 1").bind(&self.application).fetch_optional(&self.pool).await?;
        let Some(candidate) = candidate else {
            return Ok(false);
        };
        let id: Uuid = candidate.get("id");
        match self.deliver_internal(&candidate).await {
            Ok(result) => Ok(result),
            Err(error) => {
                let _=sqlx::query("UPDATE engine_submissions SET attempts=attempts+1,next_attempt_at=now()+make_interval(secs=>LEAST(300,power(2,LEAST(attempts,8)))::integer) WHERE id=$1 AND status='queued'").bind(id).execute(&self.pool).await;
                Err(error)
            }
        }
    }
}
