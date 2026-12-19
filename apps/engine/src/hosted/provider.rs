//! Durable provider dispatch; remote I/O never holds PostgreSQL authorization locks.
use super::{
    compose::Tx,
    error::{ApiError, ApiResult},
    store::{Actor, Kernel},
};
use crate::aws_mail::{Config, Provider, SendOutcome};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Row, postgres::PgRow};
use std::{path::Path, sync::Arc};
use uuid::Uuid;
pub(super) struct BoundProvider {
    pub id: Uuid,
    pub adapter: Provider,
}
pub(super) fn empty_results(recipients: impl Iterator<Item = String>) -> Value {
    Value::Object(recipients.map(|email|(email,json!({"smtpAcceptedAt":null,"bouncedAt":null,"complainedAt":null,"delayedAt":null,"rejectedAt":null,"errorCode":null}))).collect())
}
pub(super) fn delivery(row: &PgRow) -> Value {
    let transport: String = row.get("transport");
    if transport == "internal" {
        return json!({"transport":"internal","status":row.get::<String,_>("status"),"errorCode":row.get::<Option<String>,_>("error_code")});
    }
    json!({"transport":"ses","status":row.get::<String,_>("status"),"errorCode":row.get::<Option<String>,_>("error_code"),"providerMessageId":row.get::<Option<String>,_>("provider_message_id"),"providerAcceptedAt":row.get::<Option<chrono::DateTime<chrono::Utc>>,_>("provider_accepted_at").map(|v|v.to_rfc3339_opts(chrono::SecondsFormat::Secs,true)),"recipientResults":row.get::<Value,_>("recipient_results")})
}
impl Kernel {
    pub async fn enable_ses(mut self, path: &Path) -> ApiResult<Self> {
        let config = Config::read(path).map_err(|_| ApiError::invalid())?;
        if config.application != self.application {
            return Err(ApiError::invalid());
        }
        let fingerprint = config.fingerprint().map_err(|_| ApiError::invalid())?;
        let adapter = Provider::connect(config)
            .await
            .map_err(|_| ApiError::unavailable())?;
        let mut tx = self.pool.begin().await?;
        self.tenant(&mut tx, adapter.config.tenant_id).await?;
        let active: bool = sqlx::query_scalar("SELECT active FROM engine_tenants WHERE id=$1")
            .bind(adapter.config.tenant_id)
            .fetch_one(&mut *tx)
            .await?;
        if !active {
            return Err(ApiError::forbidden());
        }
        sqlx::query("INSERT INTO engine_provider_instances(id,application,tenant_id,external_key,kind,fingerprint,domain,aws_account_id,region) VALUES($1,$2,$3,'ses-dev-v1','ses',$4,$5,$6,$7) ON CONFLICT(application,external_key) DO NOTHING")
            .bind(Uuid::new_v4()).bind(&self.application).bind(adapter.config.tenant_id).bind(&fingerprint).bind(&adapter.config.domain).bind(&adapter.config.aws_account_id).bind(&adapter.config.region).execute(&mut *tx).await?;
        let row=sqlx::query("SELECT id,fingerprint,tenant_id,active FROM engine_provider_instances WHERE application=$1 AND external_key='ses-dev-v1'").bind(&self.application).fetch_one(&mut *tx).await?;
        if row.get::<String, _>("fingerprint") != fingerprint
            || row.get::<Uuid, _>("tenant_id") != adapter.config.tenant_id
            || !row.get::<bool, _>("active")
        {
            return Err(ApiError::conflict());
        }
        let id = row.get("id");
        tx.commit().await?;
        self.provider = Some(Arc::new(BoundProvider { id, adapter }));
        Ok(self)
    }
    pub(super) async fn submission_provider(
        &self,
        tx: &mut Tx<'_>,
        tenant: Uuid,
    ) -> ApiResult<Option<Uuid>> {
        let row = sqlx::query(
            "SELECT id,active FROM engine_provider_instances WHERE tenant_id=$1 AND application=$2",
        )
        .bind(tenant)
        .bind(&self.application)
        .fetch_optional(&mut **tx)
        .await?;
        match row {
            None => Ok(None),
            Some(row) => {
                let id: Uuid = row.get("id");
                if !row.get::<bool, _>("active")
                    || self.provider.as_ref().is_none_or(|p| p.id != id)
                {
                    return Err(ApiError::unavailable());
                }
                Ok(Some(id))
            }
        }
    }
    pub(super) async fn provider_update(
        &self,
        tx: &mut Tx<'_>,
        row: &PgRow,
        status: &str,
        code: Option<&str>,
    ) -> ApiResult<()> {
        let id: Uuid = row.get("id");
        sqlx::query("UPDATE engine_submissions SET status=$1,error_code=$2,completed_at=CASE WHEN $1 IN ('failed','delivered','deliveryIssue') THEN now() ELSE completed_at END WHERE id=$3").bind(status).bind(code).bind(id).execute(&mut **tx).await?;
        Self::changes(
            tx,
            row.get("account_id"),
            &[("EmailSubmission", id, "updated")],
        )
        .await?;
        sqlx::query("INSERT INTO engine_audit(id,application,tenant_id,actor_subject,action,resource_id) VALUES($1,$2,$3,'urn:kurriermail:provider:ses','submission.ses.status',$4)").bind(Uuid::new_v4()).bind(&self.application).bind(row.get::<Uuid,_>("tenant_id")).bind(id).execute(&mut **tx).await?;
        Ok(())
    }
    pub(super) async fn claim_ses(&self, candidate: &PgRow) -> ApiResult<Option<Uuid>> {
        let p = self.provider.as_ref().ok_or_else(ApiError::unavailable)?;
        let tenant: Uuid = candidate.get("tenant_id");
        let id: Uuid = candidate.get("id");
        let mut tx = self.pool.begin().await?;
        self.tenant(&mut tx, tenant).await?;
        let row=sqlx::query("SELECT * FROM engine_submissions WHERE id=$1 AND status='queued' AND provider_instance_id=$2 FOR UPDATE").bind(id).bind(p.id).fetch_optional(&mut *tx).await?;
        let Some(row) = row else {
            tx.commit().await?;
            return Ok(None);
        };
        let actor = Actor {
            tenant,
            principal: row.get("principal_id"),
            subject: candidate.get("auth_subject"),
        };
        let envelope: Value = row.get("envelope");
        let expected = envelope["mailFrom"]["email"]
            .as_str()
            .ok_or_else(ApiError::unavailable)?;
        let rights = async {
            self.lock_account(&mut tx, &actor, row.get("account_id"), true)
                .await?;
            let current = self
                .send_identity(
                    &mut tx,
                    &actor,
                    row.get("account_id"),
                    row.get("identity_id"),
                )
                .await?;
            if current != expected || !p.adapter.config.sender_allowed(expected) {
                return Err(ApiError::forbidden());
            }
            self.submission_provider(&mut tx, tenant).await?;
            Ok::<_, ApiError>(())
        }
        .await;
        if let Err(error) = rights {
            if error.status >= 500 {
                return Err(error);
            }
            self.provider_update(&mut tx, &row, "failed", Some("permissionRevoked"))
                .await?;
            tx.commit().await?;
            return Ok(None);
        }
        let attempt = Uuid::new_v4();
        let ordinal: i32 = row.get::<i32, _>("attempts") + 1;
        let envelope_hash = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&envelope).map_err(|_| ApiError::unavailable())?)
        );
        sqlx::query("INSERT INTO engine_provider_attempts(id,submission_id,tenant_id,instance_id,ordinal,source_hash,envelope_hash,status,lease_until) VALUES($1,$2,$3,$4,$5,$6,$7,'dispatching',now()+interval '90 seconds')").bind(attempt).bind(id).bind(tenant).bind(p.id).bind(ordinal).bind(row.get::<String,_>("delivery_hash")).bind(envelope_hash).execute(&mut *tx).await?;
        sqlx::query("UPDATE engine_submissions SET attempts=$1 WHERE id=$2")
            .bind(ordinal)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        self.provider_update(&mut tx, &row, "dispatching", None)
            .await?;
        tx.commit().await?;
        Ok(Some(attempt))
    }
    pub(super) async fn finish_ses(&self, attempt: Uuid, outcome: SendOutcome) -> ApiResult<()> {
        let p = self.provider.as_ref().ok_or_else(ApiError::unavailable)?;
        let mut tx = self.pool.begin().await?;
        self.tenant(&mut tx, p.adapter.config.tenant_id).await?;
        let a = sqlx::query(
            "SELECT * FROM engine_provider_attempts WHERE id=$1 AND instance_id=$2 FOR UPDATE",
        )
        .bind(attempt)
        .bind(p.id)
        .fetch_one(&mut *tx)
        .await?;
        let row = sqlx::query("SELECT * FROM engine_submissions WHERE id=$1 FOR UPDATE")
            .bind(a.get::<Uuid, _>("submission_id"))
            .fetch_one(&mut *tx)
            .await?;
        let proven: bool = a.get::<Option<String>, _>("provider_message_id").is_some();
        match outcome {
            SendOutcome::Accepted(message) => {
                if a.get::<Option<String>, _>("provider_message_id")
                    .is_some_and(|id| id != message)
                {
                    return Err(ApiError::conflict());
                }
                sqlx::query("UPDATE engine_provider_attempts SET status='accepted',provider_message_id=$1,error_code=NULL,completed_at=now() WHERE id=$2").bind(&message).bind(attempt).execute(&mut *tx).await?;
                sqlx::query("UPDATE engine_submissions SET provider_message_id=$1,provider_accepted_at=COALESCE(provider_accepted_at,now()) WHERE id=$2").bind(message).bind(row.get::<Uuid,_>("id")).execute(&mut *tx).await?;
                let status: String = row.get("status");
                self.provider_update(
                    &mut tx,
                    &row,
                    if matches!(status.as_str(), "queued" | "dispatching" | "uncertain") {
                        "providerAccepted"
                    } else {
                        &status
                    },
                    if matches!(status.as_str(), "queued" | "dispatching" | "uncertain") {
                        None
                    } else {
                        row.get::<Option<&str>, _>("error_code")
                    },
                )
                .await?;
            }
            SendOutcome::Rejected(code) if !proven => {
                sqlx::query("UPDATE engine_provider_attempts SET status='rejected',error_code=$1,completed_at=now() WHERE id=$2").bind(code).bind(attempt).execute(&mut *tx).await?;
                self.provider_update(&mut tx, &row, "failed", Some(code))
                    .await?;
            }
            SendOutcome::Uncertain if !proven => {
                sqlx::query("UPDATE engine_provider_attempts SET status='uncertain',error_code='acceptanceUncertain',completed_at=now() WHERE id=$1").bind(attempt).execute(&mut *tx).await?;
                self.provider_update(&mut tx, &row, "uncertain", Some("acceptanceUncertain"))
                    .await?;
            }
            _ => {}
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn dispatch_ses_one(&self) -> ApiResult<bool> {
        let Some(p) = &self.provider else {
            return Ok(false);
        };
        let expired:Option<Uuid>=sqlx::query_scalar("SELECT id FROM engine_provider_attempts WHERE instance_id=$1 AND status='dispatching' AND lease_until<now() ORDER BY lease_until LIMIT 1").bind(p.id).fetch_optional(&self.pool).await?;
        if let Some(id) = expired {
            self.finish_ses(id, SendOutcome::Uncertain).await?;
            return Ok(true);
        }
        let candidate=sqlx::query("SELECT s.*,p.auth_subject FROM engine_submissions s JOIN engine_principals p ON p.id=s.principal_id WHERE s.provider_instance_id=$1 AND s.transport='ses' AND s.status='queued' AND s.next_attempt_at<=now() ORDER BY s.next_attempt_at,s.id LIMIT 1").bind(p.id).fetch_optional(&self.pool).await?;
        let Some(candidate) = candidate else {
            return Ok(false);
        };
        // Finish all fallible object reads before the irreversible authorization claim.
        let bytes = self.load_bytes(candidate.get("delivery_hash")).await?;
        let envelope: Value = candidate.get("envelope");
        let from = envelope["mailFrom"]["email"]
            .as_str()
            .ok_or_else(ApiError::unavailable)?
            .to_string();
        let recipients = envelope["rcptTo"]
            .as_array()
            .ok_or_else(ApiError::unavailable)?
            .iter()
            .map(|v| {
                v["email"]
                    .as_str()
                    .map(str::to_string)
                    .ok_or_else(ApiError::unavailable)
            })
            .collect::<ApiResult<Vec<_>>>()?;
        if recipients.is_empty()
            || recipients
                .iter()
                .any(|v| !p.adapter.config.recipient_allowed(v))
        {
            return Err(ApiError::unavailable());
        }
        let Some(attempt) = self.claim_ses(&candidate).await? else {
            return Ok(true);
        };
        let outcome = p.adapter.send(attempt, from, recipients, bytes).await;
        self.finish_ses(attempt, outcome).await?;
        Ok(true)
    }
}
