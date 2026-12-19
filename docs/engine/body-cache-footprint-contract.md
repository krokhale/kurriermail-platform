# Hosted body-cache footprint contract

Agreed by the engine and application leads before implementation, under the
maintainer's selected cache scope. Implementation base is reconciled main
`3d81248ea97d6056690a589a2ef4f74dcae5c8da`, whose tree equals reviewed integration
`f7f9ce0`. Qualified runtime baseline remains `2c0c8a5`. This contract commit changes
no running service, data, schema, storage configuration or provider resource.

## Recommended boundary

Stop persisting exactly these top-level keys in `engine_emails.parsed`:

```text
bodyValues  textBody  htmlBody  attachments
```

Remove keys even when their values are null or empty. Preserve every other key
and value, including unknown keys. In particular, retain the existing `preview`,
`hasAttachment`, subject, addresses, ancestry and date semantics. Do not rebuild,
normalize, reclassify or rename anything. This is the storage policy
`omit-body-cache-v1`, not a canonical convenience-cache format version.

Keep the current metadata calculation before omission. Its preview selection
depends on the existing bounded body-value calculation and ordering; changing that
calculation could change visible results. This slice reduces persistence and
transfer, and makes no claim to eliminate that parsing/temporary allocation work.

## Dependency audit

The current hosted implementation has two Email INSERT sites: import in
`hosted/mail.rs` and shared insertion in `hosted/compose.rs`. Draft/Sent/internal
delivery, inbound provider delivery and cross-account copy reach those paths.
Copy can supply legacy cached JSON directly, so compacting only the MIME parser's
return value would let copies reintroduce the payload fields.

Every Get that selects any of the four fields (including default Get) sets
`needs_mime` and replaces them from canonical bytes. Header-only/summary reads omit
them. Parse interprets bytes independently and persists no Email. Reply, thread
assignment, draft replacement, provider alias guards and queries use the retained
header conveniences, preview or attachment boolean. Draft-input `bodyValues` is a
separate request field and remains supported. No HTTP fallback to the stored body
cache exists for an unreadable or missing raw object.

Acceptance must verify this audit with actual Get/default/Get summary/query,
reply/draft/copy and raw/part journeys. Canonical convenience-cache normalization,
its provenance/version/backfill and query/thread/provider effects remain separate.

## New writes and compatible-writer fence

Use an owning pure Rust omission helper immediately before binding metadata at
both Email INSERT sites. Remove only the four keys from the owned JSON object;
do not serialize/parse or regenerate its retained fields. Applying it again is a
no-op. This also reduces the JSON parameter payload sent by the updated engine.

Add migration `0008_body_cache_policy.sql`, defining trigger function
`engine_omit_body_cache_v1()` and row trigger `engine_emails_omit_body_cache_v1`
on **INSERT or UPDATE OF parsed**. The trigger performs the same exact
four-key omission for object-valued JSON. Existing object/null constraints retain
their rejection behavior. It does not fire on an ordinary keyword-only update.
It performs no migration-time row update.

The database fence keeps compatible old writers/copies from adding eligible
payload rows after a compaction sweep. This makes eligibility a durable checkpoint
without a per-Email worklist or new maintenance job table. Validate Rust/SQL policy
equivalence. The applied migration checksum, versioned function and enabled trigger
identify policy v1; do not add a per-Email version, general policy registry or JMAP
capability. A future policy change needs a new migration/version.

Current management operation rows store completed results and their read endpoint
reports `succeeded`. They remain unchanged; compaction does not pretend to be one
of those asynchronous operations.

Minimum compatible data-reader behavior is the qualified baseline that derives
body views from bytes. A schema-8 database is not automatically bootable by a
schema-7 binary: the existing SQLx migrator validates applied history. Keep this
deployment distinction explicit. No down migration, old-binary rollback, automatic
snapshot restore or production migration is proposed. A later rollback drill must
use an explicitly compatible forward build or a separately authorized restore.

## Operator-only preview and bounded apply

Use a small hosted maintenance CLI, not an HTTP/SDK/product feature:

```text
mail-engine hosted-cache preview --scope-file FILE
mail-engine hosted-cache apply --scope-file FILE --limit 100
```

The regular JSON scope file has exactly `application`, `tenantId` and `accountId`,
denying unknown fields. Application is 1..128 UTF-8 bytes without control characters;
both IDs are UUIDs. Default apply limit is 100; an explicit limit must be 1..100.
Database configuration uses the existing owner-only regular file named by
`KURRIER_ENGINE_DATABASE_URL_FILE`, without Auth/object/provider configuration.
The scope contains exactly one application, tenant and account. Validate
their existing ownership relationship on every command. No all-tenant default or
implicit workspace-owner mail access is introduced. The private database credential
authenticates this operator path; web users and management assertions gain no new
endpoint or content permission. Output contains scope/policy, counts and sizes,
never message content, parsed JSON, addresses, credentials or connection strings.

Open the configured existing database without starting HTTP/provider/object-store
clients. Preview uses a read-only consistent transaction and never runs migrations,
creates application/storage rows or opens an apply transaction. In particular, do
not call `Kernel::connect_objects`, whose startup currently performs those writes.
Preview may measure schema 7 and reports that the v1 write fence is absent. Apply
requires the agreed migration/checksum and enabled v1 trigger. Neither command
changes the configured database/object backend or creates AWS resources.

Preview returns this finite shape:

```text
{ policy: "omit-body-cache-v1", mode: "preview", scope,
  writeFenceActive, eligibleRows, jsonbValueBytesBefore, jsonbValueBytesAfter }
```

Byte sums cover eligible rows only; both sums are zero if none are eligible.
These sizes describe the four-key transformation at that snapshot, not physical
disk space promised to be reclaimed. Inactive account/tenant data can be explicitly
scoped by the database operator; this neither reactivates membership nor grants
mail access.

Apply performs **one** transaction, at most 1..100 eligible rows, with a bounded
statement/lock timeout of 5s/1s. Select by fixed account and key presence,
ordered by Email UUID, using row locks. `SKIP LOCKED` is safe here because there is
no advancing cursor: every subsequent call selects the remaining eligible rows
again. Zero changed rows is never taken as proof of completion.

Capture each selected row's id/account/hash/size under its row lock. Update only
`parsed = parsed - <four fixed keys>` with those same association predicates.
Compute before/after JSONB-value lengths in SQL; return aggregate counts/sizes,
not the payload, to the engine. Do not replace the row using an old serialized
copy. A deletion before selection is absent; a deletion or source change after
the lock waits and can proceed after commit. No Email is recreated, relabeled or
deleted by this command. Raw-object availability/integrity inventory is separate:
this operation requires no object I/O and does not treat the body cache as a backup.

After the update, count eligible rows in that exact scope. Return:

```text
{ policy: "omit-body-cache-v1", mode: "apply", scope,
  rowsCompactedThisCall, jsonbValueBytesBefore, jsonbValueBytesAfter,
  eligibleRowsRemaining, outcome: "more" | "complete" }
```

Only `eligibleRowsRemaining == 0` permits `complete`. Rows locked/updated by another
uncommitted transaction remain visible as eligible to that check; they are not
silently skipped to completion. If zero rows changed and rows remain, exit with
`more`; the operator can explicitly retry later. Do not start a background loop.

The row representation is the durable progress record: omission is idempotent and
the write fence makes eligibility shrink. Crash before commit changes nothing;
crash after commit but before output is safe to resolve by preview/repeating apply.
No stable first-response replay or cumulative processed count is promised. Deletes
or another operator may reduce remaining rows, so estimated percentages are not
counts of rows compacted by one caller. A fresh preview is authoritative. No job
UUID/journal/lease is needed for this inherently idempotent transformation.

No tenant/account/mailbox versions, Email/Thread/Mailbox states, change rows, mail
audit rows, flags, dates, IDs, memberships, credentials, provider attempts or SSE
events change. Operational logging is finite/content-free and cannot trigger a
retry. A batch timeout rolls back the whole transaction and reports a safe error.
Argument/file failures use `invalidRequest`, ownership mismatches `invalidScope`,
missing/incompatible policy or disabled fence `unsupportedPolicy`, and infrastructure
or timeout failures `unavailable`. Exit nonzero without raw diagnostics or payload.

## Measurements and capacity gate

Read-only measurements on 2026-12-19, PostgreSQL 18.6 with default `pglz`, using the
current isolated synthetic development corpus:

[Aggregate-only measurement artifact](evidence-cache-footprint-baseline-2026-12-19.json).

| Quantity | Bytes/count |
| --- | ---: |
| Email rows / rows with at least one target key | 60 / 60 |
| Current JSONB binary value payload total | 51,442 |
| Counterfactual payload after four-key omission | 32,367 |
| Current maximum per-row JSONB value payload | 1,164 |
| Counterfactual maximum | 812 |
| Current sum of stored parsed-value sizes | 57,659 |
| Current Email heap / total relation allocation | 131,072 / 212,992 |

The JSONB-value payload falls by 19,075 bytes (about 37.1%) in this **small** sample.
The query used `octet_length(jsonb_send(...))`; PostgreSQL's
[JSONB send implementation](https://github.com/postgres/postgres/blob/REL_18_STABLE/src/backend/utils/adt/jsonb.c)
sends a version byte plus JSON text. This measures the SQL-to-engine value payload,
excluding row/protocol framing, other columns and HTTP. It is not an HTTP bandwidth
saving: visible responses must stay equal.

Stored/compressed value size and allocated heap/TOAST/index size are different
quantities; see [PostgreSQL size functions](https://www.postgresql.org/docs/18/functions-admin.html).
The counterfactual value has not been stored, and this corpus has no large body
cache. Do not claim physical savings or a production capacity result from it.

After agreement, benchmark only in disposable databases with identical PostgreSQL,
storage/compression/index settings and synthetic metadata produced by the existing
parser: short text, highly compressible 64KiB text, varied/poorly compressible UTF-8
text, attachment-only/empty mail and many-part messages. Use both individual cohorts
and a declared mixed corpus; include enough rows to exercise TOAST.

Measure paired stored-value, heap, TOAST and index sizes; JSONB read value bytes and
Rust write-parameter bytes separately; per-batch duration/locks/buffers/WAL; and
summary/full-MIME/raw/part behavior. Compare immediate rewrite allocation with
post-ordinary-VACUUM reuse and a compact reference table. No automatic VACUUM FULL,
CLUSTER or claim that allocated files immediately shrink. No production benchmark.
Review query plans and batch-size behavior before selecting any new Email index;
the current account-leading thread index can constrain scope, but is not ordered
by account/Email UUID. No new index is selected by this design alone.

## Acceptance before readiness

- New import, draft/replacement, Sent/internal delivery, provider insertion kernel
  and legacy-source copy persist none of the four keys. Retained JSON equals the
  old calculation minus exactly those keys, including preview/hasAttachment.
- Default/selected/summary/header Get, query/sort, prepareReply, draft/copy/replay,
  raw and p_/d1_ downloads are equal before/after; unreadable MIME retains the same
  safe error/raw recovery. IDs, dates, flags, states and notifications are unchanged.
- Preview is read-only, including on the old schema; wrong application/tenant/
  account/fence fails without writes. Apply is bounded, explicitly scoped and
  metadata-only, with blocked object storage proving no object work.
- Old-compatible writes/copies cannot regrow the eligible set. Concurrent delete,
  flag update, source change, two apply callers, locked rows, empty scope and an
  uncertain commit/retry preserve data and produce honest remaining counts.
- Upgrade creates only the agreed policy schema objects/migration row, preserving
  all preexisting table/migration rows. Compaction qualification targets a new
  disposable tenant; all seven existing provider records/hashes/thread stay exactly
  unchanged in a zero-send readback. Live compaction is not authorized now.
- Record realistic physical/transfer measurements and overheads without thresholds
  that assume a particular compression ratio. API/SDK outcomes and current grant
  revocation remain covered; this adds no native-client/standard-Mail qualification.

Record this agreed four-key transform, v1 database fence, stateless progress model,
one-account scope and measurement plan in issue #5 before writing runtime/schema
code or applying maintenance. Production compaction, storage retargeting and
canonical convenience-cache reconstruction are outside this contract.
