# Hosted AWS object storage

The hosted kernel can use the real async AWS S3 SDK independently of SES or tenant
provisioning. Set `KURRIER_ENGINE_OBJECT_CONFIG` to an owner-only regular JSON file:

```json
{"version":1,"backend":"aws-s3","awsAccountId":"000000000000","region":"eu-west-1","bucket":"your-dedicated-dev-bucket","prefix":"your-isolated-namespace/v1"}
```

Values above are placeholders. Credentials use the SDK's standard provider chain;
configuration rejects credential/endpoint fields and symlinks. Startup verifies
expected bucket ownership and region. The persistent backend fence includes
account, region, bucket and prefix; changing configuration is not a data migration.
Without this file, existing filesystem/local-S3 behavior is preserved.

Content-addressed publication uses conditional S3 writes and exact readback.
Downloads validate SHA256 and stop at the existing 16MiB limit plus one byte.
Object work has bounded concurrency; the async port keeps network operations off
the Tokio blocking executor. Native SQLite retains its existing sync storage port.
Remote mail/DAV reads release database locks before I/O and recheck current access
before returning bytes. Conditional DAV writes retain their final ETag check.

This is bounded whole-message I/O, not a streaming/large-message capacity claim.
Raw MIME and RFC DAV resources are objects; decoded mail metadata/body previews
still occupy PostgreSQL as documented in rollout status. Backups, garbage
collection, S3 retention and recovery from a lost metadata database require their
own operational qualification. SES remains disabled until its separate adapter
and workers are implemented; this checkpoint sends no Internet mail.

The ignored `aws_storage` integration test needs an owner-only
`KURRIER_ENGINE_TEST_AWS_OBJECT_CONFIG_FILE` pointing at the dedicated eu-west-1
development bucket and a fresh `engine-dev-tests/<unique-run>` prefix. It creates
only synthetic objects in that namespace, including deliberately corrupt/oversize
objects. It verifies byte integrity, missing objects, conditional repeat writes
without a new version, and rejection of invalid content. It does not delete objects.

[Storage evidence](evidence-storage-2026-12-19.json) separates real AWS object checks,
HTTP/TLS behavior, ordinary Rust tests and explicitly run PostgreSQL race probes.
The latter now verifies revocation can commit while a download is blocked, and
the resumed download is denied. No native-client or SES delivery evidence is implied.

Object operations receive a shared owned job lease. Uncancellable legacy blocking
I/O and hashing/parsing tasks retain that lease inside the task; cancelling the
request cannot admit extra jobs while prior work is still running. Publication
and readback share the same lease. The explicit PG probe cancels downloads, puts
and readbacks and verifies occupied capacity is restored only after work finishes.
