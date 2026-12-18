# Recovery and membership hardening

Member `active:false` means removal from the workspace. In one transaction the
engine disables membership, clears all account Read/Modify and Send-as grants,
and permanently revokes that principal's tenant device credentials. Reactivation
restores neither permissions nor credentials. Other users and workspaces remain
unchanged. Tenant suspension remains temporary and preserves assignments.

The credential kernel checks Argon2 hashes outside database locks with four
concurrent verification slots, then checks current tenant, principal, membership,
credential scope and account rights. Existing sessions recheck those conditions
per operation. IMAP/SMTP account selection uses
`c_<credential UUID>.a_<account UUID>`; DAV uses `c_<credential UUID>` and separate
collection permissions. This is a tested kernel for future protocol adapters,
not PostgreSQL native socket support.

Email/import stages bounded MIME work outside its mutation transaction. It then
rechecks access and `ifInState` at the serialized write boundary, applies valid
items and commits changes, UIDs and audit together. Invalid items appear in
`notCreated`; infrastructure failure rolls back the batch. A lost response is
uncertain and must be reconciled rather than blindly replayed.

Subjectless messages expose null subject, message ID, reply/reference IDs and
sent date when absent. This applies to old cached summaries without rewriting
message bytes. Distinct management/delegation public keys are required at startup.
JMAP method failures emit safe failed outcomes even when HTTP status is 200.

The evidence file records 20 isolated PostgreSQL HTTP cases, the same 20 over
verified TLS, 33 imported Rust regressions, warnings-denied Clippy and two explicit
real-PostgreSQL probes. The probes test existing credential sessions through
remove/rejoin and force a concurrent mutation during blocked import blob work.
Audit-failure injection confirms rollback of flags, memberships, UIDs and change
state without leaking raw database errors through responses or logs.

The real-PG Rust probes are ignored in the ordinary suite because they require an
explicit disposable database. Run them separately against a loopback database
named `engine_auth_test_<unique suffix>` using a private URL file:

```sh
KURRIER_ENGINE_TEST_DATABASE_URL_FILE=/private/dev/test-database-url \
  cargo test --locked -p mail-engine --test hosted_pg -- --ignored
```

Tests mutate that database. Never select the application fixture or production.
See [source and log fingerprints](evidence-hardening-2026-12-18.json). No native
client or external delivery qualification is inferred from these checks.

The [capacity follow-up](evidence-capacity-2026-12-18.json) adds a shared UID
allocator. Reaching its boundary is a server mutation failure, so a batch cannot
mistake an allocation failure for a per-item client error and commit earlier
partial changes. The real-PG journey covers batch import, move, draft replacement,
queue/Sent acceptance and recipient delivery; old memberships, bytes, flags,
change state and UID frontiers remain intact. Queued delivery can resume once
capacity is available, without duplicate copies. Normal APIs never wrap or reset
UIDs. Boundary counters in tests belong only to disposable synthetic databases.
