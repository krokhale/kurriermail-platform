# Hosted engine rollout status

The [noncreate Email mutation candidate](email-mutation-preview.md) passes author
Rust/HTTP/TLS, rollback and old vendor replay checks. Independent focused acceptance,
the preserving restart from ff4 to 6436 and actual no-send SDK/S3 pass. All existing
rows/history/configuration and seven prior provider records/bytes/statuses remain
preserved. [Evidence](evidence-email-mutation-2026-12-19.json) separates the broad
baseline, corrected field diagnostic and focused checks. No schema/store/send or
production change is selected.

The [Email/query boundary preview](email-query-preview.md) passes author checks
for strict arguments/numerics/capacity/windows and explicit resync over the same
query policy. Independent review, the preserving restart from 217 to ff4aa8f and
actual no-send SDK/S3 pass. All 32 tables/247 columns, nine migration records, four
configurations plus binding remain equal, and separate readback retains all seven
provider records/hashes/threads/statuses. [Evidence](evidence-email-query-2026-12-19.json)
separates ownership and checks. No schema/search/history/store or production
rollout is selected.

The [Copy original-fraction correction](copy-contract.md#original-fraction-correction-checkpoint)
is qualified on development runtime 2170534 after independent exact-source review
and a preserving restart from 89f. All rows/columns/nine migration records and
four runtime configurations plus binding remain equal. Actual no-send SDK/S3 and
separate seven-provider-record/hash/thread/status readback pass; historical
timestamps and Import/global Date policies are unchanged. [Evidence](evidence-copy-date-precision-2026-12-19.json)
records scoped checks, old-receipt compatibility and limits. No production rollout
or existing-tenant maintenance occurred.

The [Email/import boundary preview](mail-import-preview.md) implements the frozen
request/item/source/date/commit contract with no migration or storage retarget.
Independent source review, a preserving development restart from 1560 to 89f77c0
and the actual no-send SDK/S3 journey pass. Every preexisting row/column and nine
migration records remained equal, four runtime configurations plus tenant binding
are unchanged, and all seven prior provider records/hashes/threads/statuses pass
separate readback. [Evidence](evidence-mail-import-2026-12-19.json) records checks
and limits. No production deployment or existing-tenant maintenance occurred.

The [changes boundary preview](mail-changes-preview.md) implements the frozen
Mailbox/Email/Thread argument, cursor and atomic-page contract over the existing
journal. Author/independent checks, the preserving development restart and actual
no-send SDK/S3 qualification pass with [revisioned evidence](evidence-mail-changes-2026-12-19.json).
All existing rows/migrations/configuration and seven provider proofs survived.
The retained failed SDK fixture attempt and its source-only correction are
separately attributed. No schema, history, writer or SSE format change is added.

The [Mailbox/query completion preview](mailbox-query-preview.md) has passing
author Rust/PostgreSQL/HTTP/TLS checks for bounded filters, tree ordering, paging,
source/work guards and resync. Independent engine/SDK review, the preserving
development restart and actual SDK/S3 qualification also pass; [revisioned evidence](evidence-mailbox-query-2026-12-19.json)
separates full baseline from focused cleanup. All existing tables/migrations and
seven provider proofs survived, with zero sends. It adds no schema or order/
subscription persistence and does not qualify production or standard Mail.

The PostgreSQL hosted runtime is a verified local integration preview. It is not
the already-qualified standalone SQLite native-client profile. Do not combine
their evidence into a production or cross-client parity claim.

| Area | Current evidence | Remaining gate |
| --- | --- | --- |
| Accounts and grants | Real PG, SDK, independent source review; explicit shared-account and per-address access, atomic removal/rejoin | Production Auth/key lifecycle and operational configuration |
| Mail API | Immutable IDs, shared state, durable changes/hints, reference threads/replies, bounded query grammar; MIME/parts have engine, independent SDK/S3 and browser checks | Complete standard JMAP, body search, streaming/capacity and broader MIME semantics |
| Contacts/Calendar | Canonical RFC bytes, independent collection grants, conditional edits, recurrence/DST/exceptions, SDK/browser checks | Native PG DAV adapter and broader selected editor capabilities |
| Compose/internal delivery | Immutable drafts, attachments, current Send-as, queue/Sent atomicity, Bcc removal; reviewed SDK and browser journeys | Production operational qualification and remaining standard submission semantics |
| Native IMAP/SMTP/DAV | Imported standalone behavior and client evidence remain attributed to SQLite | Port adapters to the PG kernel and rerun Apple/Thunderbird/Outlook cases with shared users and revocation |
| Internet mail | Isolated SES/S3 dev send/receive, recipient feedback, observed-wire reply continuity; seven deliberate accepted jobs preserved | General domain lifecycle, durable envelope inventory/backfill, outage/DLQ drill and production hosting |
| Hosting and recovery | Loopback HTTP/TLS fixture, additive migrations, application kill/restart with preserved data | Public-origin/listener/proxy configuration, persistent metadata deployment, backup/restore and operational recovery drill |

Development PostgreSQL uses disposable stores; application restart tests do not
qualify persistent-volume failure or production disaster recovery. Existing
filesystem/S3 blob interfaces are reusable, but selecting a production store and
moving backend identity require an explicit data migration/recovery plan.

The [metadata body-cache policy](body-cache-maintenance.md) removes four unused
body/part keys from new PostgreSQL Email metadata while retaining preview,
attachment boolean and existing header conveniences. Its additive write fence
does not rewrite old rows; explicit one-account compaction has its own bounded
operator command and qualification. Selected body/MIME reads derive from the
canonical blob. The synthetic TOAST/transfer benchmark distinguishes compressed
values, allocated relation size and SQL payload; it is not storage-scale evidence.
Streaming (objects still buffer up to16MiB), representative capacity, broader
convenience-cache reconciliation and operational rollout remain separate gates.

An internal hosted pilot needs one coherent configured runtime: paid workspace
provisioning, explicit account assignments, verified users, actual receive/read/
draft/send/status/revoke journeys and observable recovery. Sent means the engine
accepted a submission attempt. Internal delivery means recipient mailbox commits;
neither implies acceptance by an Internet provider or delivery to an external user.

Native-client pilot access additionally needs the PG protocol ports. Until then,
the local web/SDK preview and standalone native development profile are separate
qualifications. No production deployment, main merge or live customer delivery is
authorized by these source changes. The PR report records exact current review,
browser evidence and any pending approval; transient machine/chat details stay
outside Git.

## Hosted conversation milestone

The subsequent [thread/reply preview](thread-reply-contract.md) adds account-scoped
reference-and-subject grouping, immutable IDs, Thread changes/SSE, collapsed query
results, reply/reply-all preparation and structured reply headers. Existing singleton
rows remain stable; ambiguous late bridges do not merge already published groups.
The [RFC coverage matrix](jmap-completeness.md) lists outstanding standard JMAP
work. This milestone adds no provider, Internet delivery or native protocol claim.

## MIME preview

The [MIME contract](mime-parts-contract.md) now has engine implementation and
[behavior evidence](evidence-mime-2026-12-19.json). Metadata summaries avoid object
reads; selected MIME reads and decoded part downloads use current grants before
and after bounded I/O/CPU. Independent engine review and actual SDK/S3/browser qualification passed; the
fixture upgrade preserved every preexisting metadata and migration row. Final
readback preserved all seven prior SES job statuses and canonical hashes, with
zero new sends. This checkpoint changes no migrations, stored bytes,
existing Email/thread IDs or live provider job outcomes.

## Cross-account copy preview

[Email/copy](copy-contract.md) now has metadata-only copy, independent cleanup
outcomes, current-grant checks and a two-phase metadata journal. It changes no
raw bytes, schema, credentials or provider jobs. Author HTTP/TLS and isolated
phase/revocation/restart/rollback probes, independent review and actual SDK/S3
qualification pass. The final denied-replay refinement and seven-job no-send
readback are included in the revisioned evidence. This is not an atomic-move or
external-client qualification.

## Email/parse preview

[Read-only blob interpretation](email-parse-contract.md) adds origin-bound nested
message parts without importing mailbox records or publishing derived payloads.
Author Rust/HTTP/TLS and blocked-read permission/expiry/cancellation checks,
independent engine review and actual SDK/S3 qualification pass. Upgrade metadata
preservation and a no-send seven-job raw-hash/status/thread readback also pass.
Existing frontends remain unchanged. Native IMAP recursive guards
are retained; neither native PostgreSQL parity nor full Mail conformance follows.

## Canonical header preview

[Explicit header projections](header-projections-contract.md) share seven parsed
forms across root Get/Parse and MIME nodes. Root-header-only Get can recover
headers without decoding an unreadable body; full MIME and Parse stay strict.
Metadata summaries retain their database fast path and existing cache/state.
Author Rust/HTTP/verified-TLS, independent reviews and the unchanged actual SDK/S3
journey pass. The evidence retains two earlier integration failures and their
reviewed corrections. Every fixture upgrade preserves current metadata/migration
rows, including failed test records; final readback preserves all seven prior SES
job statuses, canonical hashes and the original browser thread with zero sends.
No frontend or native-client qualification is added. That selector checkpoint did
not rewrite convenience caches. The separately qualified versioned repair below
still leaves general reconciliation, full-body semantics and other standard Mail
gates open.

The body-cache policy has independent source/PG/CLI review and an actual SDK/S3
before/after qualification. The additive isolated-development upgrade preserved
all preexisting rows/history; only two newly prepared test account scopes were
compacted. Fresh writers leave no eligible rows, and a no-send readback preserves
all seven prior provider proofs. Existing product accounts/production compaction
and capacity rollout remain unselected; see the owning evidence.

## Canonical convenience-cache and local reply context

[Schema9 and bounded reconstruction](canonical-header-cache-maintenance.md) now
have author Rust/HTTP/verified-TLS/PG/S3 checks, independent engine review and a
phased actual SDK/S3 journey. The preserving development upgrade left every old
column and migration checksum unchanged at startup; only two newly prepared
synthetic accounts were then reconstructed. Canonical field and Date-order repairs
publish atomic Email changes while preserving raw bytes, IDs, existing thread keys
and frozen replay results. Equal views stamp without false changes. Local parent
context is optional and current-grant checked; it adds no remote namespace bridge.

Final inactive previews found no legacy rows or writer regrowth in those scopes.
Separate read-only verification retained all seven provider hashes, thread IDs and
outcomes with zero new sends. [Revisioned evidence](evidence-canonical-header-cache-2026-12-19.json)
retains the transfer-budget finding/correction and exact ownership of reused and
independent checks. This selects no broader account reconstruction, production
deployment, external-client/native-PG parity or standard Mail advertisement.
Frozen facts add measured metadata overhead; no database-shrink or scale claim is
made. The subsequent Get read checkpoint is recorded below.

## Existing Get read boundary

The [bounded Get preview](get-preview.md) now has author and independent source,
Rust/HTTP/PG checks, author verified TLS and an actual SDK/S3 read journey. The
coordinated development restart preserved all 32 table contents/columns and the
complete nine-migration history. Exact raw/part bytes, mail/thread/mailbox state,
finite count errors and current access pass; a separate read-only check retains
all seven prior provider proofs with zero new sends. No reconstruction or schema
change was performed. [Evidence](evidence-get-2026-12-19.json) separates original
full checks from the focused Number correction and records its parser-precision
exception. Identity/body/default limits, standard capabilities, external/native
clients, search/MIME creation, capacity and production rollout remain open.
