# Scoped canonical header reconstruction

This command implements the [agreed v2 contract](canonical-header-cache-contract-draft.md).
The scoped development checkpoint has passed author checks, independent review
and phased SDK/S3 qualification; see the
[revisioned evidence](evidence-canonical-header-cache-2026-12-19.json). It does not
establish standard Mail, native PostgreSQL protocol or external mail-client
conformance. No startup backfill is performed.

## Configuration and preview

Use an owner-only database URL file in `KURRIER_ENGINE_DATABASE_URL_FILE` and an
owner-only scope JSON file with exactly `application`, `tenantId`, `accountId`.
Never put the database URL or credentials in arguments, Git, logs or receipts.

```text
mail-engine hosted-header-cache preview --scope-file /private/scope.json
```

Preview starts no Kernel, migration, object client, Auth, provider or HTTP worker.
It recognizes exact schema8 history as legacy0, or exact schema9 history and the
owning function/trigger fence. It reports policy/mode/scope, writeFenceActive,
rowsByFormat{legacy0,legacy1,canonical2}, remainingRows=legacy0+legacy1. Counts do
not predict how many visible fields need repair. A disabled/mismatched fence is
not permission to apply. Unknown structural history fails unsupportedPolicy.

## Upgrade and explicit application

The selected development upgrade quiesces the old runtime first. Its preservation
receipt must compare every preexisting table column and migration1..8 checksum,
and validate only the six new default0/null columns plus migration9. The old
schema8 executable rejects schema9; rollback is not a supported old-binary restart.
The **new** schema9 binary retains the existing `hosted-cache` storage-only policy.
No zero-downtime or production-upgrade claim follows.

For the phased SDK qualification, upgrade alone must be handed back for the mixed
phase before any reconstruction. Only the two newly recorded synthetic scopes and
their final agreed eligible counts may then be applied. Historical provider and
application accounts are outside this selection.

```text
mail-engine hosted-header-cache apply --scope-file /private/scope.json --limit 10
mail-engine hosted-header-cache apply --scope-file /private/scope.json --limit 10 --after CANONICAL-UUID
```

Apply requires the existing object configuration: `KURRIER_ENGINE_OBJECT_CONFIG`
for the async S3 adapter, or the existing filesystem configuration and data root.
Its identity must equal the stored application storage identity. There is no
retarget/initialization, object write, Auth/SES configuration or worker startup.
The command cannot fetch remote MIME resources or repair missing objects.

One invocation attempts at most10 logical rows and one distinct raw-object load
up to16MiB, with a64MiB interpreted/formatted work budget. Legacy JSON snapshots
are fetched one at a time with a transfer bound and charged to that same budget.
Only contiguous UUID-order rows sharing the first hash reuse its root projection;
every source/size/cache/fact association is checked independently. A second hash
stops before that unattempted row with sourceBudget. A work-budget item likewise
does not advance the cursor. SQL stages have finite statement timeouts; final row
transactions also use a1s lock timeout.
The initial charged cache is decoded once. Final row locking compares transient
whole-cache/fact digests in PostgreSQL and returns only a Boolean match; it cannot
transfer a concurrently enlarged JSON value back to the operator. The update
sends only the eleven-field canonical patch and preserves other JSON server-side.

The bounded task reads **root headers only**. Malformed body CTE does not prevent
repairing valid headers, and existing strict full-MIME/Parse errors remain. Raw
bytes, IDs, thread keys, preview, hasAttachment, unknown JSON, flags, folders and
four-key body omission are retained. Frozen facts retain the original grouping and
draft Message-ID behavior. The task never reassigns an existing thread.

## Receipts, progress and failure

Each acknowledged row commits independently, with any observable Email repair
and normal query invalidation in the same transaction. No Thread/Mailbox change
is invented. Equal eleven fields **and equal effective Date sort tuple** produce
an event-free stamp. Equal wire Date with a repaired effective tuple is still
query-observable and emits the Email update. Only Email/query policy advances to
v3 at the runtime transition; Mailbox/query retains v2.

Stdout is one finite JSON receipt. Retain it privately, including failures.

- attemptedRows, committedRows, viewChangedRows are invocation counts; committed
  means acknowledged commits. Source failures and changed/busy skips have separate
  counters. rawLoadsAttempted, validatedSourceBytes and workBytes are bounded work
  measurements, not network-transfer or storage-capacity claims.
- lastAttempted identifies the last attempted UUID. nextAfter never passes a
  budget-skipped or uncertain-commit row. A passEnd with remaining>0 requires an
  explicit new pass/reconciliation; new legacy copies may regrow eligibility.
- Only authoritative remainingRows0 with no error/uncertain commit yields complete.
  Missing/corrupt/root-invalid sources remain unresolved and are not fabricated.
- Preflight scope/config/history/fence failures return nonzero sanitized stderr,
  no receipt and no writes. Per-item source failures normally return more/exit0.
- A later database/commit/final-count failure returns a **partial error receipt**,
  nonzero exit and finite sanitized code. Earlier commits remain durable. If the
  count is unavailable it is null. Lost commit acknowledgement sets commitUncertain;
  acknowledged counts are lower bounds and the cursor stays conservative. Re-preview
  before resuming. There is no response journal or automatic retry.

The command does not loop automatically or compact PostgreSQL heap/TOAST storage.
The [facts footprint measurement](evidence-header-facts-footprint-2026-12-19.json)
shows incremental metadata overhead, including high/worst-case hash lists. Neither
that measurement nor selected logical-cache changes imply disk shrink or scale
readiness. Missing source recovery, broader account backfill and canonical-codec
format upgrades require separately selected work.

## Selected development qualification

The preserving schema8-to9 upgrade compared every preexisting public-table column
and migration1..8 checksum; only migration9 and the six default0/null columns were
added. Startup performed no reconstruction. The application-owned three-phase
SDK/S3 journey passed prepare on schema8, mixed reads/new writes before repair,
and verify after the explicitly selected scopes. Only two new synthetic accounts
were reconstructed: source11 commits/10 observable updates over11 calls, target3
commits/3 updates over2 calls. The equal-view stamp was event-free. Both completed
with remaining0 and no error or uncertain commit.

After verification disabled that test tenant, read-only previews found source16
and target4 canonical2 rows, no legacy0/1 rows, active fences and remaining0.
There was no further apply. A separate read-only comparison preserved all seven
earlier provider records, canonical hashes, thread IDs and outcomes, with zero new
sends. Existing product accounts, other runtimes and frontends were not repaired.
These checks qualify the bounded development operation, not general backfill or
capacity. The evidence retains the original transfer-budget defect, its focused
correction, reused checks and independent source attribution.
