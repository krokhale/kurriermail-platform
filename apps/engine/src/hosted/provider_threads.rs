//! Fixed development SES compatibility rule, qualified from an observed round trip.
//! Tokens are grouping hints, never authentication or permission evidence.
use super::{compose::Tx, error::ApiResult, store::Kernel, threads::valid_message_id};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;
fn observed_token(token: &str) -> Option<&str> {
    if !valid_message_id(token) {
        return None;
    }
    let (opaque, domain) = token.rsplit_once('@')?;
    // Exact demonstrated domain only; not a suffix rule or a fabricated RFC ID.
    (domain == "eu-west-1.amazonses.com").then_some(opaque)
}
impl Kernel {
    // Called only by authenticated SES receipt/feedback ingestion, while the
    // provider's tenant transaction is held, before publishing recipient Emails.
    // A late proof never rewrites an already-bound key or published thread.
    pub(super) async fn bind_observed_ses_thread_keys(
        &self,
        tx: &mut Tx<'_>,
        account: Uuid,
        parsed: &Value,
    ) -> ApiResult<()> {
        let namespace: String = sqlx::query_scalar(
            "SELECT encode(sha256(convert_to(engine_thread_subject($1),'UTF8')),'hex')",
        )
        .bind(parsed["subject"].as_str().unwrap_or_default())
        .fetch_one(&mut **tx)
        .await?;
        self.bind_observed_ses_tokens(tx, account, parsed, &namespace)
            .await
    }
    pub(super) async fn bind_observed_ses_tokens(
        &self,
        tx: &mut Tx<'_>,
        account: Uuid,
        parsed: &Value,
        namespace: &str,
    ) -> ApiResult<()> {
        let Some(p) = &self.provider else {
            return Ok(());
        };
        let tokens = ["references", "inReplyTo", "messageId"]
            .into_iter()
            .flat_map(|field| {
                parsed[field]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(100)
                    .filter_map(Value::as_str)
            })
            .filter(|id| observed_token(id).is_some())
            .collect::<BTreeSet<_>>();
        if tokens.is_empty() {
            return Ok(());
        }
        let ids = tokens
            .iter()
            .filter_map(|id| observed_token(id).map(str::to_string))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let rows=sqlx::query("SELECT a.provider_message_id,s.thread_id FROM engine_provider_attempts a JOIN engine_submissions s ON s.id=a.submission_id AND s.tenant_id=a.tenant_id WHERE a.instance_id=$1 AND a.status='accepted' AND a.provider_message_id=ANY($2) AND s.account_id=$3 AND s.tenant_id=$4 AND EXISTS(SELECT 1 FROM engine_emails e WHERE e.account_id=s.account_id AND e.thread_id=s.thread_id AND COALESCE(e.header_operational_facts,engine_header_operational_facts_v1(e.parsed))->>'subjectHash'=$5)")
            .bind(p.id).bind(ids).bind(account).bind(p.adapter.config.tenant_id).bind(namespace).fetch_all(&mut **tx).await?;
        let mut candidates: BTreeMap<String, Vec<Uuid>> = BTreeMap::new();
        for row in rows {
            candidates
                .entry(row.get("provider_message_id"))
                .or_default()
                .push(row.get("thread_id"));
        }
        for token in tokens {
            let Some(threads) = observed_token(token).and_then(|id| candidates.get(id)) else {
                continue;
            };
            if threads.len() != 1 {
                continue;
            }
            sqlx::query("INSERT INTO engine_thread_keys(account_id,subject_hash,message_hash,thread_id) VALUES($1,$2,$3,$4) ON CONFLICT(account_id,subject_hash,message_hash) DO NOTHING")
                .bind(account).bind(namespace).bind(format!("{:x}",Sha256::digest(token.as_bytes()))).bind(threads[0]).execute(&mut **tx).await?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_actual_valid_tokens_in_the_exact_observed_domain_can_correlate() {
        assert_eq!(
            observed_token("opaque.Provider-ID@eu-west-1.amazonses.com"),
            Some("opaque.Provider-ID")
        );
        for invalid in [
            "opaque.Provider-ID",
            "<opaque.Provider-ID@eu-west-1.amazonses.com>",
            "opaque.Provider-ID@other.example.invalid",
            "opaque.Provider-ID@eu-west-1.amazonses.com.evil.invalid",
            "opaque.Provider-ID@us-east-1.amazonses.com",
            "bad id@eu-west-1.amazonses.com",
        ] {
            assert!(observed_token(invalid).is_none());
        }
    }
}
