# From local prototype to a Kurrier canary

Status: architecture proposal under #2, not deployment approval. The native prototype, local recovery tests and lifecycle soak are useful evidence; they do not replace the missing application/delivery/security contracts. No production date or cost saving is established.

## Smallest useful first release

Keep SES as Kurrier's Internet receipt/sending edge. This engine supplies IMAP, authenticated submission, authoritative mailbox state and a narrow application API. It does not need to become an Internet port-25 MTA, spam platform or deliverability operation for the first Kurrier integration. The later maintainer-selected [DAV direction](dav-direction.md) adds standalone CalDAV/CardDAV to this engine before Kurrier/SES integration; the earlier DAV-only-in-Kurrier plan is superseded. Existing services remain in place until a verified migration. Unrelated Worker jobs stay in Kurrier.

Start with a single fenced write owner per metadata store, supervised restart and independently verified recovery. Choose the hosted metadata backend explicitly: the current SQLite prototype is not a distributed service; PostgreSQL is a candidate, not a completed migration or a requirement inferred merely from the language. Horizontal ownership/change propagation needs separate design and crash evidence.

## Proposed application contract

These are proposed responsibilities, not implemented routes or a frozen SDK:

| Surface | Required contract |
| --- | --- |
| Mailbox provisioning | A versioned API maps caller-scoped external keys to generic mailboxes. Kurrier owns workspace/billing policy; engine IDs alone grant nothing. |
| Principals/grants | Separate client credentials, application identity and local administration. Explicit scopes for provisioning, grants, delivery, submission, content and change reads. Managing an account does not implicitly grant API content-read permission. Define sharing and revocation first. |
| Inbound delivery | Accept exact raw bytes through a bounded authenticated stream, trusted receipt identity and explicit authorized mailbox targets. Avoid arbitrary fetch URLs/unrestricted object keys. Per-receipt/per-mailbox fan-out is transactional; retries after deletion must not recreate intentionally expunged mail. |
| Submission | An application-supplied scoped idempotency key maps to one durable receipt/outbox item; key/body/envelope conflicts reject. Persist provider attempts and uncertain acceptance. Raw SMTP retries remain distinct attempts unless a separately agreed policy says otherwise; Message-ID is not a safe universal key. |
| Message operations | API and IMAP call the same mailbox transaction code for append, flags, copy/move and expunge. Preserve stable membership IDs and UIDs; do not add a second mutable Kurrier mailbox truth. |
| Changes | A resumable, authorization-scoped feed records changes/tombstones in the mailbox transaction. Define cursor retention/full-resync behavior and a durable indexing outbox; in-memory Tokio notifications alone are insufficient. |
| Outcomes | Capture, queued work, provider acceptance, recipient delivery, bounce and inbox placement are separate states with authenticated adapter evidence. A Sent copy is not delivery evidence. |

First API design work must settle authentication/enrollment/revocation, sharing, idempotency and change retention before dependent endpoints are implemented. Proposed metadata adds applications/scopes, grants, trusted delivery receipts/targets, submission attempts/outbox and durable changes/tombstones. Agree exact uniqueness/transaction boundaries in the owning child; do not silently expand the prototype tables into a production queue.

## Gates and current gaps

| Gate | Current evidence | Still required before customer use |
| --- | --- | --- |
| Client/protocol behavior | Native Apple Mail with synthetic accounts; real-TLS byte/UID/isolation/IDLE/attachment/draft tests | Broader client/offline resync, complete mandatory baseline audit, nested message sections/Unicode/hierarchy cases and deliberate extension choices |
| Untrusted input | Reproduced MIME process abort fixed with pre-parse bounds; session/line/literal limits | Sustained adversarial parsing/slow-client/resource testing and independent review; one guard is not security certification |
| Credentials/isolation | Synthetic owner accounts, Argon2id and scoped folder lookups | App-password lifecycle, session/grant revocation, rate limits, tenant/API isolation and Kurrier's existing shared-mailbox/scrypt compatibility |
| Storage/recovery | Immutable checksums, backend identity fence, real local S3 outage/reply-loss tests, private consistent snapshot/filesystem restore | Actual chosen provider/IAM/TLS/network setup, encrypted/offsite backups, scheduled restore drills, retention/GC and verified disk-loss recovery |
| Operations | Loopback verified TLS and bounded object execution; safe receipt logs | Selected Linux host/image evidence, readiness/health, memory/capacity budgets, service supervision, TLS renewal/reload/expiry alerts and upgrade/rollback runbook |
| Delivery/application | Capture-only receipts and retry diagnostics; read-only Kurrier seam inventory | Authenticated API, inbound routing/fan-out/tombstones, durable outbox, SES feedback/uncertain acceptance and Web/index reconciliation |
| Migration | None performed | Inventory Dovecot namespaces/UIDs/flags, app passwords, sharing and Postfix SASL coupling; verified import/cutover/rollback without losing mail or reviving deleted mail |
| Release | Private draft source and author-run tests | Maintainer license choice, dependency/advisory decisions, independent review, reproducible selected-host artifact and explicit rollout approval |

The S3 development profile deliberately allows only loopback endpoints and explicit synthetic credentials. The server deliberately binds only loopback and captures `.test` submissions. Replacing those guards is a separately selected deployment/security change, not the final step of a local smoke test. No public/cloud credentials or existing production data should be used to fill these gaps casually.

## Rollout proposal

1. Finish local correctness/recovery and review the architecture decisions above.
2. Build the narrow API/adapter against synthetic Kurrier fixtures, with replay, revocation and reconciliation tests.
3. Use a separately approved private remote canary with synthetic accounts; verify the actual host, TLS renewal, provider access, restore and resource limits.
4. Prepare a one-mailbox maintainer canary with migration evidence and rollback. Obtain explicit selection before real provider/customer operations.
5. Expand to paid mailboxes only after observed canary results and maintainer approval. Keep rollback and reconciliation available throughout.

The next discussion should choose the API/auth and metadata/retention contracts and the project's license. Those decisions are more useful now than treating fast prototype progress as a production deadline.
