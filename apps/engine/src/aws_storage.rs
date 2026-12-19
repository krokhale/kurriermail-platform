//! Real AWS S3 adapter; no mail-provider/tenant binding or credential JSON.
use crate::{
    blob::{MAX_BLOB, validate},
    object::{ObjectFuture, ObjectLease, ObjectStore},
};
use anyhow::{Result, anyhow, ensure};
use aws_config::{BehaviorVersion, Region};
use aws_sdk_s3::{Client, error::ProvideErrorMetadata, primitives::ByteStream};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, time::Duration};
use tokio::io::AsyncReadExt;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    version: u32,
    backend: String,
    aws_account_id: String,
    region: String,
    bucket: String,
    prefix: String,
}
impl Config {
    pub fn read(path: &Path) -> Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        ensure!(
            metadata.is_file()
                && metadata.permissions().mode() & 0o077 == 0
                && metadata.len() <= 65536,
            "object configuration must be an owner-only regular file"
        );
        let value: Self = serde_json::from_slice(&fs::read(path)?)
            .map_err(|_| anyhow!("invalid object configuration"))?;
        value.validate()?;
        Ok(value)
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1 && self.backend == "aws-s3",
            "unsupported object configuration"
        );
        ensure!(
            self.aws_account_id.len() == 12
                && self.aws_account_id.bytes().all(|b| b.is_ascii_digit()),
            "invalid AWS account binding"
        );
        ensure!(
            (3..=32).contains(&self.region.len())
                && self
                    .region
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !self.region.starts_with('-')
                && !self.region.ends_with('-'),
            "invalid AWS region"
        );
        ensure!(
            (3..=63).contains(&self.bucket.len())
                && self.bucket.bytes().all(|b| b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(b, b'-' | b'.'))
                && self.bucket.parse::<std::net::IpAddr>().is_err(),
            "invalid AWS bucket"
        );
        ensure!(
            !self.prefix.is_empty()
                && self.prefix.len() <= 128
                && !self
                    .prefix
                    .split('/')
                    .any(|p| p.is_empty() || p == "." || p == "..")
                && self
                    .prefix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/_-.".contains(&b)),
            "invalid object namespace"
        );
        Ok(())
    }
}
pub struct S3Objects {
    client: Client,
    bucket: String,
    prefix: String,
    owner: String,
    identity: String,
}
impl S3Objects {
    pub async fn connect(config: Config) -> Result<Self> {
        config.validate()?;
        let sdk = aws_config::defaults(BehaviorVersion::latest())
            .region(Region::new(config.region.clone()))
            .load()
            .await;
        let client = Client::from_conf(
            aws_sdk_s3::config::Builder::from(&sdk)
                .timeout_config(
                    aws_sdk_s3::config::timeout::TimeoutConfig::builder()
                        .operation_timeout(Duration::from_secs(30))
                        .operation_attempt_timeout(Duration::from_secs(10))
                        .build(),
                )
                .retry_config(
                    aws_sdk_s3::config::retry::RetryConfig::standard().with_max_attempts(3),
                )
                .build(),
        );
        let head = client
            .head_bucket()
            .bucket(&config.bucket)
            .expected_bucket_owner(&config.aws_account_id)
            .send()
            .await
            .map_err(|_| anyhow!("AWS object namespace unavailable"))?;
        ensure!(
            head.bucket_region() == Some(config.region.as_str()),
            "AWS bucket region mismatch"
        );
        let identity = format!(
            "aws-s3-v1:{:x}",
            Sha256::digest(format!(
                "{}\n{}\n{}\n{}",
                config.aws_account_id, config.region, config.bucket, config.prefix
            ))
        );
        Ok(Self {
            client,
            bucket: config.bucket,
            prefix: config.prefix,
            owner: config.aws_account_id,
            identity,
        })
    }
    pub fn identity(&self) -> String {
        self.identity.clone()
    }
    fn key(&self, hash: &str) -> String {
        format!("{}/blobs/{hash}", self.prefix)
    }
}
impl ObjectStore for S3Objects {
    fn load<'a>(&'a self, hash: &'a str, lease: ObjectLease) -> ObjectFuture<'a, Option<Vec<u8>>> {
        Box::pin(async move {
            validate(hash, None)?;
            let response = match self
                .client
                .get_object()
                .bucket(&self.bucket)
                .key(self.key(hash))
                .expected_bucket_owner(&self.owner)
                .send()
                .await
            {
                Ok(value) => value,
                Err(error) if error.as_service_error().is_some_and(|e| e.is_no_such_key()) => {
                    return Ok(None);
                }
                Err(_) => return Err(anyhow!("AWS object read failed")),
            };
            ensure!(
                response
                    .content_length()
                    .is_none_or(|n| n >= 0 && n <= MAX_BLOB as i64),
                "object exceeds message limit"
            );
            let mut bytes = Vec::new();
            response
                .body
                .into_async_read()
                .take((MAX_BLOB + 1) as u64)
                .read_to_end(&mut bytes)
                .await
                .map_err(|_| anyhow!("AWS object body read failed"))?;
            let hash = hash.to_owned();
            tokio::task::spawn_blocking(move || {
                let _lease = lease;
                validate(&hash, Some(&bytes))?;
                Ok(Some(bytes))
            })
            .await
            .map_err(|_| anyhow!("object validation task failed"))?
        })
    }
    fn put<'a>(
        &'a self,
        hash: &'a str,
        bytes: Vec<u8>,
        lease: ObjectLease,
    ) -> ObjectFuture<'a, ()> {
        Box::pin(async move {
            let reference = hash.to_owned();
            let validation_lease = lease.clone();
            let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
                let _lease = validation_lease;
                validate(&reference, Some(&bytes))?;
                Ok(bytes)
            })
            .await
            .map_err(|_| anyhow!("object validation task failed"))??;
            match self
                .client
                .put_object()
                .bucket(&self.bucket)
                .key(self.key(hash))
                .expected_bucket_owner(&self.owner)
                .if_none_match("*")
                .content_type("application/octet-stream")
                .body(ByteStream::from(bytes))
                .send()
                .await
            {
                Ok(_) => Ok(()),
                Err(error)
                    if error.as_service_error().and_then(|e| e.code())
                        == Some("PreconditionFailed") =>
                {
                    ensure!(
                        self.load(hash, lease).await?.is_some(),
                        "existing AWS object unavailable"
                    );
                    Ok(())
                }
                Err(_) => Err(anyhow!("AWS object publication failed")),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn private_object_config_rejects_credentials_endpoints_and_ambiguous_namespaces() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("objects.json");
        let valid = json!({"version":1,"backend":"aws-s3","awsAccountId":"000000000000","region":"eu-west-1","bucket":"owned-dev-fixture","prefix":"fixture/v1"});
        fs::write(&path, serde_json::to_vec(&valid).unwrap()).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(Config::read(&path).is_ok());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(Config::read(&path).is_err());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        for (field, value) in [
            ("accessKey", "never-a-credential"),
            ("endpoint", "https://invalid.invalid"),
            ("prefix", "fixture/../other"),
            ("prefix", "fixture/./other"),
            ("region", "invalid/region"),
        ] {
            let mut invalid = valid.clone();
            invalid[field] = json!(value);
            fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
            assert!(Config::read(&path).is_err());
        }
        fs::write(&path, serde_json::to_vec(&valid).unwrap()).unwrap();
        let link = root.path().join("link.json");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(Config::read(&link).is_err());
    }
}
