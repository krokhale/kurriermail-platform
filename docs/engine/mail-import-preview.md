# Bounded Email/import preview

The existing method now follows the [frozen boundary contract](email-import-contract-proposal.md),
[recorded before code](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7866465435)
at 7e8d208. One imports.rs owner replaces the old complete-map deserializer and
single-caller upload_metadata path. It reuses the same uploads, immutable object
port, current grants, canonical metadata/frozen facts, thread/UID/journal/audit
writes. No schema, store, quota, new source origin or replay journal is added.

Only `accountId`, `emails`, `ifInState` are accepted. Protocol creation-key syntax and
the 100-item bound precede item semantics; overflow is requestTooLarge. Account
aliases do not resolve silently. Current Modify is checked before private source
errors and an already stale guard avoids object work. The final serialized
transaction checks access/state again. The existing write decoder, emitted v1
states, SSE and accepted replay results are unchanged; an alias guard's spelling
need not echo as canonical oldState.

Each item is validated independently. Missing/wrong/unknown fields and invalid
blob/folder/keyword/date values return finite invalidProperties, with only the
known property names when available. Malformed bounded message structure is
invalidEmail; a source individually above 16 MiB is item tooLarge. Descriptions,
raw diagnostics and arbitrary unknown field names are omitted. Legitimate
neighbors still import. Unknown, foreign, expired, wrong-owner and unsupported
sources share the same safe blobId property error. New responses do not use item
notFound for those cases; the SDK accepts that older native error for compatibility.

Email/import resolves mailboxIds creation keys inside its own item boundary.
Unresolved references and alias collisions fail only that item. Only concrete
folders in the target account are accepted, and no arbitrary blob/keyword/text
is rewritten. Normal method result references and successful created-ID export
remain. Direct kernel callers without a Request map delegate to the same owner.

## Preparation, bounds and cancellation

Only exact canonical private `u_UUID` handles for this current actor/account/tenant
are selected. Other blob origins remain a preview gap. Every origin is checked
separately even when several legitimate handles share a physical hash. Fixed
source columns are captured before I/O; each distinct hash is loaded once and
its actual length checked immediately against the registered size. Contradictory
registered sizes or missing/corrupt backing data yield method serverFail, not a
misleading property error. No later load starts after an actual-size mismatch.

Numeric `maxImportSourceBytes=16777216` and `maxImportWorkBytes=67108864` are outside
the Boolean feature map. Existing import/method advertisement is sufficient;
Session state reflects the added limits. No standard capability is implied.
The source cap is registered-size admission before I/O and a successful validated-
source bound. The unchanged port bounds each load to 16 MiB; a deliberately corrupt
registered size can exceed declared remaining allowance on one failing load.
This is not a new hard aggregate transport interface.

One cumulative work ledger meters input/metadata processing, parsed/prepared
copies, eventual SQL JSON transfers and a conservative allowance for bounded
frozen facts and final item maps. Existing MIME preflight is reused. Before its
recursive allocation, import checks conservative header/part buffer admission;
legacy body decoders are charged before their bounded buffers are allocated.
Base64 cleaning, robust quoted-printable filtering/CRLF expansion and charset
output bounds are included. Successful outputs are preserved; no new decoder or
strict-body rejection policy is introduced by metering. JSON metering streams to
a counting sink instead of allocating a temporary serialized buffer first.
The 64 MiB ledger is logical work/admission, not a physical heap or scale measurement.

Hash grouping deduplicates I/O, with metadata extraction AND retained clones in
the owned blocking worker. The object-capacity lease survives cancellation until
that work actually completes. Writes are then ordered by creation key as before,
so I/O deduplication cannot change the native immutable thread-assignment order.
No raw I/O or MIME processing is held inside the final write transaction.
Source/work admission failure makes no mail write or partial success response.

## Commit boundary, results and dates

The final transaction rechecks current Modify/guard, exact upload owner/scope/
hash/size and `expires_at > clock_timestamp()`, then locks/checks its complete folder
set. A stale association cannot publish metadata prepared from other bytes.
Each actual item uses a savepoint; known client failures roll back that item.
Unexpected SQL/constraint, integrity, audit or UID-capacity failure rolls back the
outer batch, including earlier successful savepoints. Do not infer a durable
partial commit from intermediate preparation or an eventual method error.

Every success gets a fresh Email ID and canonical blob handle. Intentional
duplicate imports keep exact shared immutable bytes and independent mutable
flags/memberships/dates; existing grouping may share their thread. There is no
hash/Message-ID import deduplication, source deletion, Send-as or submission side
effect. created/notCreated partition all input keys; empty maps are null. Native
oldState/newState reflect the final serialized boundary, not the earlier source
snapshot. Empty/all-failed calls allocate no UID, audit or change record.

Explicit receivedAt keeps existing offset/zero-fraction and other chrono lexical
compatibility. Reject signed/expanded year spelling, normalized UTC outside
year 0..9999, leap seconds and any ORIGINAL nonzero fractional digit after the
sixth, including digits beyond parser precision. Long exact zero tails remain
accepted. SQLx binary roundtrip/range design evidence is recorded separately;
no copy/global Date policy or old timestamp is changed.

For omission, unfold/remove comments before selecting a Received trace's terminal
semicolon and reuse the existing canonical Date codec. Choose the first valid,
storage-representable trace in wire order; skip malformed/unrepresentable entries.
If none qualifies, use one final-transaction clock value for all fallback items.
The Date header is not a substitute. Headers are untrusted metadata, never routing
or permission evidence. Exact original bytes are preserved, including malformed
known CTE bodies that still permit raw/header recovery while full MIME reads fail.

The SDK owner preserves importMessages' signature and composes imports.ts into
the existing client. It binds complete per-key results, distinct logical IDs and
nullable state/progress while keeping blobs opaque and valid partial successes.
There is no automatic retry, split or import mutation UUID. A lost commit response
is uncertain and needs explicit reconciliation; a repeated intentional call may
create additional independent copies.

## Verification and remaining gates

Final source verification passed 85 ordinary Rust tests (12 ignored), all-target
Clippy with warnings denied, formatting, and a build. The immutable tested binary
passed all 122 HTTP cases in 111.225 s, all 122 verified-TLS cases in 119.098 s,
and the explicit guarded-import PostgreSQL journey in 1.06 s. All 17 captured
source/dependency fingerprints and the binary digest matched after these checks.
HTTP and TLS counts are separate runs of the same suite, not 244 distinct cases.

Owning checks include six ordinary Rust import journeys, five new hosted HTTP/TLS
cases and the extended explicit guarded-import PostgreSQL probe in hosted_pg.rs.
It uses only its own engine_auth_test_* database/local gated store and checks
post-I/O state, one load/hash, registered admission before loads, contradictory
sizes, first actual mismatch/no subsequent load, valid-neighbor survival after
expiry, retargeted-source denial, current Modify loss and cancelled-work capacity.
Existing publication/readback cancellation checks remain. The full suite also
covers fatal UID and audit rollback. Other ignored PG/AWS cases are not counted
executed. A standalone design probe is not runtime method qualification.

Retained author failures: first compilation lost a still-needed Get import and
used an unavailable serde Map method; both were corrected. A test-only unused
variable was used for its intended inconsistent-size assertion. The first focused
HTTP run assumed wildcard selection over a created object map; it was corrected
to the supported scalar reference plus an explicit metadata Get without changing
reference behavior. Final source additionally moved all metadata clones under
the blocking lease and preserved creation-key write order before re-verification.
Failed and intermediate logs remain distinct; overlapping counts are not summed.

Independent engine review at 89f77c0 passed its own 85 Rust tests (12 ignored),
122 HTTP cases in 120.524 s, explicit gated import PostgreSQL journey in 1.01 s,
Clippy with warnings denied, formatting and build. Verified TLS remains separate
author evidence. No confirmed blocker was found.

The coordinated owned development restart from 1560 to the exact reviewed binary
preserved every row and all 247 columns across 32 tables, all nine migration
records, four runtime configurations and the tenant binding. Health and exact
process command were read back. The original engine and both frontends remain
unchanged; no new schema, apply, store or grant change occurred during restart.

The unchanged reviewed SDK qualifier then passed its first actual S3 run in
5.740820042 s (process 6.155625 s). It asserted Session limits before data, used
only a fresh synthetic tenant and disabled that tenant in finally. A separate
read-only verifier retained all seven prior provider records, canonical hashes,
thread IDs and statuses (five delivered, two deliveryIssue), with zero sends.
These executions are attributed to the SDK owner, not the engine reviewer.

[Final evidence](evidence-mail-import-2026-12-19.json) records exact revisions,
reviews, immutable SDK evidence and protected receipt hashes. Final documentation
source-equivalence review and original engine-first normal-main integration are
PR workflow gates. Existing-tenant maintenance, production rollout, external-client
authentication, full Mail, native PostgreSQL protocol adapters and UI remain
separate inventory items.
