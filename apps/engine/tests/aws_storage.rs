//! Explicit real-AWS probe. All writes are synthetic and confined to a fresh dev prefix.
use anyhow::{Result, anyhow, ensure};
use mail_engine::{
    aws_storage::{Config, S3Objects},
    object::ObjectStore,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{env, fs};

#[tokio::test]
#[ignore = "requires an owner-only engine-dev-tests/* AWS object configuration"]
async fn aws_objects_are_bounded_verified_and_conditionally_immutable() -> Result<()> {
    let path = env::var("KURRIER_ENGINE_TEST_AWS_OBJECT_CONFIG_FILE")?;
    let config: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let bucket = config["bucket"]
        .as_str()
        .ok_or_else(|| anyhow!("test bucket missing"))?;
    let prefix = config["prefix"]
        .as_str()
        .ok_or_else(|| anyhow!("test prefix missing"))?;
    let owner = config["awsAccountId"]
        .as_str()
        .ok_or_else(|| anyhow!("test account missing"))?;
    ensure!(
        config["region"] == "eu-west-1"
            && bucket.starts_with("kurriermail-platform-dev-")
            && bucket.ends_with("-store")
            && prefix.starts_with("engine-dev-tests/"),
        "isolated development object namespace required"
    );
    let lease = std::sync::Arc::new(
        std::sync::Arc::new(tokio::sync::Semaphore::new(1))
            .acquire_owned()
            .await?,
    );
    let objects = S3Objects::connect(Config::read(path.as_ref())?).await?;
    let body = format!("Synthetic object integrity {}\r\n", uuid::Uuid::new_v4()).into_bytes();
    let hash = format!("{:x}", Sha256::digest(&body));
    ensure!(
        objects.load(&hash, lease.clone()).await?.is_none(),
        "fresh test object already exists"
    );
    objects.put(&hash, body.clone(), lease.clone()).await?;
    ensure!(
        objects.load(&hash, lease.clone()).await? == Some(body.clone()),
        "object readback differs"
    );
    let sdk = aws_config::defaults(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("eu-west-1"))
        .load()
        .await;
    let client = aws_sdk_s3::Client::new(&sdk);
    let head = client
        .head_object()
        .bucket(bucket)
        .key(format!("{prefix}/blobs/{hash}"))
        .expected_bucket_owner(owner)
        .send()
        .await
        .map_err(|_| anyhow!("owned test object head failed"))?;
    let version = head
        .version_id()
        .ok_or_else(|| anyhow!("dev versioning missing"))?
        .to_owned();
    objects.put(&hash, body.clone(), lease.clone()).await?;
    let repeated = client
        .head_object()
        .bucket(bucket)
        .key(format!("{prefix}/blobs/{hash}"))
        .expected_bucket_owner(owner)
        .send()
        .await
        .map_err(|_| anyhow!("owned test repeat head failed"))?;
    ensure!(
        repeated.version_id() == Some(version.as_str()),
        "idempotent publication created another version"
    );
    let wrong = "0".repeat(64);
    ensure!(
        objects.put(&wrong, body, lease.clone()).await.is_err(),
        "hash mismatch accepted"
    );
    ensure!(
        objects.load(&wrong, lease.clone()).await?.is_none(),
        "invalid input was published"
    );
    let expected = format!("{:x}", Sha256::digest(b"expected synthetic content"));
    client
        .put_object()
        .bucket(bucket)
        .key(format!("{prefix}/blobs/{expected}"))
        .expected_bucket_owner(owner)
        .body(aws_sdk_s3::primitives::ByteStream::from_static(
            b"corrupt synthetic test content",
        ))
        .send()
        .await
        .map_err(|_| anyhow!("owned corruption fixture publication failed"))?;
    ensure!(
        objects.load(&expected, lease.clone()).await.is_err(),
        "corrupt object returned as valid"
    );
    let large = vec![b'x'; mail_engine::blob::MAX_BLOB + 1];
    let large_hash = format!("{:x}", Sha256::digest(&large));
    ensure!(
        objects
            .put(&large_hash, large.clone(), lease.clone())
            .await
            .is_err(),
        "oversize publication accepted"
    );
    ensure!(
        objects.load(&large_hash, lease.clone()).await?.is_none(),
        "oversize input was published"
    );
    client
        .put_object()
        .bucket(bucket)
        .key(format!("{prefix}/blobs/{large_hash}"))
        .expected_bucket_owner(owner)
        .body(aws_sdk_s3::primitives::ByteStream::from(large))
        .send()
        .await
        .map_err(|_| anyhow!("owned oversize fixture publication failed"))?;
    ensure!(
        objects.load(&large_hash, lease.clone()).await.is_err(),
        "oversize remote object returned"
    );
    // Test objects are retained as evidence in this fresh prefix, never a live namespace.
    Ok(())
}
