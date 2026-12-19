# Blob storage contract

Mail metadata references immutable SHA-256 content through `BlobStorage`. The engine verifies bytes before publication and reads back/verifies the stored object before committing mailbox/submission metadata. A failed/uncertain storage write may leave an unreferenced object; it must not produce an acknowledged mailbox message. No garbage collector or automatic migration exists yet.

## Filesystem

The local default remains filesystem for compatibility with the running demo. Files are private, written and fsynced to a temporary path, published by hard link and followed by a directory fsync. Existing objects are checked, not silently replaced after corruption. Reads are capped at 16 MiB and checksum verified.

## S3-compatible development backend

Set `MAIL_ENGINE_BLOB_BACKEND=s3` and `MAIL_ENGINE_S3_CONFIG=/absolute/path/to/private-profile.json`. The owner-only, non-symlink JSON file contains endpoint, bucket, region, prefix, access_key and secret_key. Credentials are explicit: no ambient AWS profile, IAM role or metadata discovery is used. Keep the file outside Git.

```json
{
  "endpoint": "http://127.0.0.1:9000",
  "bucket": "synthetic-mail",
  "region": "local",
  "prefix": "isolated-demo",
  "access_key": "YOUR_LOCAL_FIXTURE_ACCESS_KEY",
  "secret_key": "YOUR_LOCAL_FIXTURE_SECRET_KEY"
}
```

This prototype accepts only loopback origins. HTTP is permitted only for the isolated local storage fixture; IMAP and SMTP still require verified TLS. There is no claim of live AWS validation or production S3 readiness. Objects are addressed below the configured namespace; put/get requests have bounded timeouts and library retries are disabled so uncertain writes are surfaced. Object calls are synchronous internally but execute off the Tokio connection workers behind a shared four-operation gate. Waiting connection work is bounded by the 64-session limit; a cancelled caller does not release a still-running operation's permit. This is not full async streaming or a throughput/capacity claim. Metadata-only FETCH and SEARCH avoid object reads; full MIME/body work still needs bytes.

## Backend identity

`storage_configuration` stores one backend identity for the metadata database. Filesystem stores use a versioned filesystem identity. S3 identity binds normalized endpoint, region, bucket and namespace; credential rotation alone does not change it. A mismatched configuration is rejected, including silently pointing existing filesystem messages at S3. This is a single-backend-per-metadata-instance design; a future mixed-backend migration requires its own schema/cutover work.

Existing filesystem prototype data initializes its identity without moving any bytes. Back up both metadata and its actual backend before a later migration. Changing configuration is not migration or restoration.

## Independent testing

The base protocol suite works without Python packages. Optional S3 tests require Python 3.10+ and the pinned `tests/requirements-s3.txt` in a separate virtual environment:

```sh
python3 -m venv .local/s3-test-venv
.local/s3-test-venv/bin/python -m pip install -r tests/requirements-s3.txt
.local/s3-test-venv/bin/python tests/protocol.py --binary target/debug/mail-engine --cert "$MAIL_ENGINE_TLS_CERT" --key "$MAIL_ENGINE_TLS_KEY" --ca /path/to/local-root.pem --s3-profile /path/to/private-local-s3-profile.json
```

The test SDK checks actual object bytes independently. Every run uses an isolated object namespace and disposable metadata/accounts; a test-only loopback proxy can reject storage or drop an accepted PUT response. Cleanup is restricted to that run’s namespace. Local S3-compatible behavior is distinct from AWS/provider, replication, disk-loss, backup, migration, capacity and cost evidence.
