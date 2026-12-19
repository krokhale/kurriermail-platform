//! Isolated SES/SQS adapter. Provider resource selection is private configuration,
//! never delegated API input. Credentials remain in the standard AWS SDK chain.
use anyhow::{Result, anyhow, ensure};
use aws_config::{BehaviorVersion, Region};
use aws_sdk_sesv2::{Client as Ses, error::ProvideErrorMetadata};
use aws_sdk_sqs::{Client as Sqs, types::QueueAttributeName};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, time::Duration};
use uuid::Uuid;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    version: u32,
    pub application: String,
    pub tenant_id: Uuid,
    pub aws_account_id: String,
    pub region: String,
    pub domain: String,
    transport: String,
    pub configuration_set: String,
    pub receipt_rule_arn: String,
    pub arrival: Arrival,
    pub inbound: Queue,
    pub feedback: Queue,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Arrival {
    pub bucket: String,
    pub prefix: String,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Queue {
    pub queue_url: String,
    pub topic_arn: String,
}
impl Config {
    pub fn read(path: &Path) -> Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        ensure!(
            metadata.is_file()
                && metadata.permissions().mode() & 0o077 == 0
                && metadata.len() <= 65536,
            "private provider file required"
        );
        let config: Self = serde_json::from_slice(&fs::read(path)?)
            .map_err(|_| anyhow!("invalid provider configuration"))?;
        config.validate()?;
        Ok(config)
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1
                && self.transport == "ses-all"
                && self.region == "eu-west-1"
                && self.domain == "engine-dev.kurriermail.com",
            "unsupported provider profile"
        );
        ensure!(
            !self.application.is_empty()
                && self.application.len() <= 128
                && !self.tenant_id.is_nil(),
            "invalid application binding"
        );
        ensure!(
            self.aws_account_id.len() == 12
                && self.aws_account_id.bytes().all(|b| b.is_ascii_digit()),
            "invalid AWS account binding"
        );
        let name = |s: &str| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        };
        ensure!(name(&self.configuration_set), "invalid configuration set");
        let ses_prefix = format!(
            "arn:aws:ses:{}:{}:receipt-rule-set/",
            self.region, self.aws_account_id
        );
        let rule = self
            .receipt_rule_arn
            .strip_prefix(&ses_prefix)
            .and_then(|s| s.split_once(":receipt-rule/"));
        ensure!(
            rule.is_some_and(|(set, rule)| name(set) && name(rule)),
            "invalid receipt rule binding"
        );
        ensure!(
            (3..=63).contains(&self.arrival.bucket.len())
                && self
                    .arrival
                    .bucket
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-.".contains(&b)),
            "invalid arrival bucket"
        );
        ensure!(
            !self.arrival.prefix.is_empty()
                && self.arrival.prefix.len() <= 128
                && self.arrival.prefix.ends_with('/')
                && !self
                    .arrival
                    .prefix
                    .trim_end_matches('/')
                    .split('/')
                    .any(|s| s.is_empty() || s == "." || s == "..")
                && self
                    .arrival
                    .prefix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-/".contains(&b)),
            "invalid arrival prefix"
        );
        for queue in [&self.inbound, &self.feedback] {
            let url = url::Url::parse(&queue.queue_url)?;
            let expected_host = format!("sqs.{}.amazonaws.com", self.region);
            let parts = url
                .path()
                .trim_start_matches('/')
                .split('/')
                .collect::<Vec<_>>();
            ensure!(
                url.scheme() == "https"
                    && url.host_str() == Some(expected_host.as_str())
                    && url.port().is_none()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.query().is_none()
                    && url.fragment().is_none()
                    && parts.len() == 2
                    && parts[0] == self.aws_account_id
                    && name(parts[1]),
                "invalid queue endpoint"
            );
            let topic = format!("arn:aws:sns:{}:{}:", self.region, self.aws_account_id);
            ensure!(
                queue.topic_arn.strip_prefix(&topic).is_some_and(name),
                "invalid topic binding"
            );
        }
        ensure!(
            self.inbound.queue_url != self.feedback.queue_url
                && self.inbound.topic_arn != self.feedback.topic_arn,
            "queues must be independent"
        );
        Ok(())
    }
    pub fn fingerprint(&self) -> Result<String> {
        Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(self)?)))
    }
    pub fn sender_allowed(&self, email: &str) -> bool {
        email
            .rsplit_once('@')
            .is_some_and(|(_, domain)| domain == self.domain)
    }
    pub fn recipient_allowed(&self, email: &str) -> bool {
        self.sender_allowed(email)
            || matches!(
                email,
                "success@simulator.amazonses.com"
                    | "bounce@simulator.amazonses.com"
                    | "complaint@simulator.amazonses.com"
            )
    }
}
pub struct Provider {
    pub config: Config,
    pub ses: Ses,
    pub sqs: Sqs,
    pub s3: aws_sdk_s3::Client,
}
pub enum SendOutcome {
    Accepted(String),
    Rejected(&'static str),
    Uncertain,
}
impl Provider {
    pub async fn connect(config: Config) -> Result<Self> {
        config.validate()?;
        let sdk = aws_config::defaults(BehaviorVersion::latest())
            .region(Region::new(config.region.clone()))
            .load()
            .await;
        let caller = aws_sdk_sts::Client::from_conf(
            aws_sdk_sts::config::Builder::from(&sdk)
                .timeout_config(
                    aws_sdk_sts::config::timeout::TimeoutConfig::builder()
                        .operation_timeout(Duration::from_secs(15))
                        .build(),
                )
                .build(),
        )
        .get_caller_identity()
        .send()
        .await
        .map_err(|_| anyhow!("AWS caller identity unavailable"))?;
        ensure!(
            caller.account() == Some(config.aws_account_id.as_str()),
            "AWS caller account mismatch"
        );
        let ses = Ses::from_conf(
            aws_sdk_sesv2::config::Builder::from(&sdk)
                .retry_config(
                    aws_sdk_sesv2::config::retry::RetryConfig::standard().with_max_attempts(1),
                )
                .timeout_config(
                    aws_sdk_sesv2::config::timeout::TimeoutConfig::builder()
                        .operation_timeout(Duration::from_secs(30))
                        .operation_attempt_timeout(Duration::from_secs(25))
                        .build(),
                )
                .build(),
        );
        let sqs = Sqs::from_conf(
            aws_sdk_sqs::config::Builder::from(&sdk)
                .retry_config(
                    aws_sdk_sqs::config::retry::RetryConfig::standard().with_max_attempts(3),
                )
                .timeout_config(
                    aws_sdk_sqs::config::timeout::TimeoutConfig::builder()
                        .operation_timeout(Duration::from_secs(90))
                        .operation_attempt_timeout(Duration::from_secs(25))
                        .build(),
                )
                .build(),
        );
        let s3 = aws_sdk_s3::Client::from_conf(
            aws_sdk_s3::config::Builder::from(&sdk)
                .retry_config(
                    aws_sdk_s3::config::retry::RetryConfig::standard().with_max_attempts(3),
                )
                .timeout_config(
                    aws_sdk_s3::config::timeout::TimeoutConfig::builder()
                        .operation_timeout(Duration::from_secs(30))
                        .operation_attempt_timeout(Duration::from_secs(10))
                        .build(),
                )
                .build(),
        );
        let reads = Ses::from_conf(
            aws_sdk_sesv2::config::Builder::from(&sdk)
                .retry_config(
                    aws_sdk_sesv2::config::retry::RetryConfig::standard().with_max_attempts(3),
                )
                .timeout_config(
                    aws_sdk_sesv2::config::timeout::TimeoutConfig::builder()
                        .operation_timeout(Duration::from_secs(30))
                        .operation_attempt_timeout(Duration::from_secs(10))
                        .build(),
                )
                .build(),
        );
        // GetEmailIdentity in SDK1.154 cannot deserialize AWS's legitimate
        // partial default MailFromAttributes (missing required enum). The bounded
        // identity list supplies exactly the readiness facts this profile needs;
        // do not patch provider response bodies or invent a MAIL FROM status.
        let mut token = None;
        let mut ready = false;
        for _ in 0..10 {
            let page = reads
                .list_email_identities()
                .page_size(100)
                .set_next_token(token)
                .send()
                .await
                .map_err(|_| anyhow!("SES identity readiness unavailable"))?;
            if let Some(identity) = page
                .email_identities()
                .iter()
                .find(|i| i.identity_name() == Some(config.domain.as_str()))
            {
                ready = identity.sending_enabled()
                    && identity
                        .verification_status()
                        .is_some_and(|v| v.as_str() == "SUCCESS")
                    && identity
                        .identity_type()
                        .is_some_and(|v| v.as_str() == "DOMAIN");
                break;
            }
            token = page.next_token().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        ensure!(ready, "SES domain not ready");
        let set = reads
            .get_configuration_set()
            .configuration_set_name(&config.configuration_set)
            .send()
            .await
            .map_err(|_| anyhow!("SES configuration set unavailable"))?;
        ensure!(
            set.sending_options().is_none_or(|v| v.sending_enabled()),
            "SES sending disabled"
        );
        let arrival = s3
            .head_bucket()
            .bucket(&config.arrival.bucket)
            .expected_bucket_owner(&config.aws_account_id)
            .send()
            .await
            .map_err(|_| anyhow!("arrival namespace unavailable"))?;
        ensure!(
            arrival.bucket_region() == Some(config.region.as_str()),
            "arrival region mismatch"
        );
        for queue in [&config.inbound, &config.feedback] {
            let attrs = sqs
                .get_queue_attributes()
                .queue_url(&queue.queue_url)
                .attribute_names(QueueAttributeName::QueueArn)
                .attribute_names(QueueAttributeName::Policy)
                .attribute_names(QueueAttributeName::RedrivePolicy)
                .send()
                .await
                .map_err(|_| anyhow!("provider queue unavailable"))?;
            let attrs = attrs
                .attributes()
                .ok_or_else(|| anyhow!("queue attributes missing"))?;
            let queue_name = queue.queue_url.rsplit('/').next().unwrap_or_default();
            ensure!(
                attrs.get(&QueueAttributeName::QueueArn)
                    == Some(&format!(
                        "arn:aws:sqs:{}:{}:{queue_name}",
                        config.region, config.aws_account_id
                    )),
                "queue ownership mismatch"
            );
            let policy: serde_json::Value = serde_json::from_str(
                attrs
                    .get(&QueueAttributeName::Policy)
                    .ok_or_else(|| anyhow!("queue policy missing"))?,
            )?;
            let bound = policy["Statement"].as_array().is_some_and(|statements| {
                statements.iter().any(|s| {
                    s["Effect"] == "Allow"
                        && s["Principal"]["Service"] == "sns.amazonaws.com"
                        && s["Condition"]["ArnEquals"]["aws:SourceArn"] == queue.topic_arn
                })
            });
            ensure!(
                bound && attrs.contains_key(&QueueAttributeName::RedrivePolicy),
                "queue source/dead-letter binding missing"
            );
        }
        Ok(Self {
            config,
            ses,
            sqs,
            s3,
        })
    }
    pub async fn send(
        &self,
        attempt: Uuid,
        from: String,
        recipients: Vec<String>,
        bytes: Vec<u8>,
    ) -> SendOutcome {
        use aws_sdk_sesv2::{
            primitives::Blob,
            types::{Destination, EmailContent, MessageTag, RawMessage},
        };
        let tag = match MessageTag::builder()
            .name("engine-attempt")
            .value(attempt.to_string())
            .build()
        {
            Ok(v) => v,
            Err(_) => return SendOutcome::Rejected("internalFailure"),
        };
        let raw = match RawMessage::builder().data(Blob::new(bytes)).build() {
            Ok(v) => v,
            Err(_) => return SendOutcome::Rejected("internalFailure"),
        };
        let result = self
            .ses
            .send_email()
            .from_email_address(from)
            .destination(
                Destination::builder()
                    .set_to_addresses(Some(recipients))
                    .build(),
            )
            .content(EmailContent::builder().raw(raw).build())
            .configuration_set_name(&self.config.configuration_set)
            .email_tags(tag)
            .send()
            .await;
        match result {
            Ok(response) => match response
                .message_id()
                .filter(|id| !id.is_empty() && id.len() <= 2048)
            {
                Some(id) => SendOutcome::Accepted(id.to_string()),
                None => SendOutcome::Uncertain,
            },
            Err(error) => match error.as_service_error().and_then(|e| e.code()) {
                Some("TooManyRequestsException" | "LimitExceededException") => {
                    SendOutcome::Rejected("providerThrottled")
                }
                Some(
                    "MailFromDomainNotVerifiedException"
                    | "AccountSuspendedException"
                    | "SendingPausedException",
                ) => SendOutcome::Rejected("domainNotReady"),
                Some("MessageRejected" | "BadRequestException" | "NotFoundException") => {
                    SendOutcome::Rejected("providerRejected")
                }
                _ => SendOutcome::Uncertain,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn provider_config_is_private_fixed_scope_and_credential_free() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("ses.json");
        let valid = json!({"version":1,"application":"test-app","tenantId":Uuid::new_v4(),"awsAccountId":"000000000000","region":"eu-west-1","domain":"engine-dev.kurriermail.com","transport":"ses-all","configurationSet":"owned-dev","receiptRuleArn":"arn:aws:ses:eu-west-1:000000000000:receipt-rule-set/owned-dev:receipt-rule/owned-dev","arrival":{"bucket":"owned-dev-arrival","prefix":"inbound/"},"inbound":{"queueUrl":"https://sqs.eu-west-1.amazonaws.com/000000000000/owned-inbound","topicArn":"arn:aws:sns:eu-west-1:000000000000:owned-inbound"},"feedback":{"queueUrl":"https://sqs.eu-west-1.amazonaws.com/000000000000/owned-feedback","topicArn":"arn:aws:sns:eu-west-1:000000000000:owned-feedback"}});
        let write = |v: &serde_json::Value| {
            fs::write(&path, serde_json::to_vec(v).unwrap()).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        };
        write(&valid);
        let config = Config::read(&path).unwrap();
        assert!(config.recipient_allowed("alice@engine-dev.kurriermail.com"));
        assert!(config.recipient_allowed("bounce@simulator.amazonses.com"));
        assert!(!config.recipient_allowed("person@kurriermail.com"));
        assert!(!config.recipient_allowed("other@simulator.amazonses.com"));
        for field in ["credentials", "endpoint", "accessKey"] {
            let mut v = valid.clone();
            v[field] = json!("forbidden");
            write(&v);
            assert!(Config::read(&path).is_err());
        }
        for (field, value) in [
            ("domain", "kurriermail.com"),
            ("region", "us-east-1"),
            ("transport", "internal"),
        ] {
            let mut v = valid.clone();
            v[field] = json!(value);
            write(&v);
            assert!(Config::read(&path).is_err());
        }
        let mut v = valid.clone();
        v["inbound"]["queueUrl"] =
            json!("https://sqs.eu-west-1.amazonaws.com/999999999999/foreign");
        write(&v);
        assert!(Config::read(&path).is_err());
        write(&valid);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(Config::read(&path).is_err());
    }
}
