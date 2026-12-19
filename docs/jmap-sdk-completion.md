# JMAP and SDK completion

Track this phase in [issue5](https://github.com/krokhale/kurriermail-platform/issues/5).
The existing hosted foundation remains a local development preview. The engine
lead owns the [RFC coverage matrix](engine/jmap-completeness.md) on the stacked
engine branch; its rows determine remaining work, not an SDK method count.

The first application checkpoint centralizes typed mailbox/message reads, query,
durable changes, import and guarded message updates in `@kurrier/engine`. Web
server actions authenticate the product session and pass the resulting actor;
the SDK signs delegated requests and the engine checks current permissions.
Compose and seeded mail use the same SDK. No application mail tables are added.

Mail and Submission capabilities are separate. The SDK selects capabilities per
method, allowing standard and preview methods to coexist without claiming that
standard Mail enables sending. Single-method helpers accept the first response
for their call ID because submission may append an implicit Email/set response.
They preserve safe method/item errors and never automatically retry writes.

The real SDK journey covers immutable draft replacement/replay, current Send-as,
internal queued-to-delivered processing, Bcc stripping, external-recipient rejection,
independent duplicate imports, guarded flag/membership changes, unchanged raw bytes,
Email/Mailbox changes and denial after grant revocation using an existing Session.
SDK fixtures additionally cover capability separation, partial import results,
expired-cursor/full-resync errors, malformed responses and private diagnostics.

The conversation checkpoint implements the engine's reference-based
[thread/reply contract](engine/thread-reply-contract.md) through typed SDK methods.
Mail lists collapse conversations after the engine's filter/sort; the reading pane
links individual messages in chronological order, preserving existing URLs. It
shows at most100 recent conversation members plus the selected older member.
Reply and Reply all use explicit routes and engine-prepared recipients/ancestry.
Bcc is never copied. Reply headers are frozen with the draft intent and preserved
when a saved draft is reloaded or replaced. Only explicit header fields are forwarded
by the action; no arbitrary submitted object is spread into an authorized request.

Real SDK coverage includes reverse arrival, collapsed queries, Thread changes,
Reply-To/self-exclusion/deduplication, MIME ancestry, stable Message-ID through
replacement/replay, local delivery and separate account thread IDs. Independent
engine checks built exact eab5599 and passed51 HTTP/PG cases plus an old-v8 upgrade
probe preserving existing mail/IDs/raw bytes. Other engine checks retain author
attribution in its evidence files.

Desktop and390px phone browser checks used synthetic Bob/Support with the already
approved Send-as grant. Two imported messages appear as one conversation; parent
and child navigation works. A direct reply was saved, reloaded, revised and delivered.
Reply all preserved the expected Cc and omitted Bcc. An external Cc was rejected
without leaving the draft; removing it, replacing the draft and sending succeeded.
Queued-to-delivered status and a four-message conversation were observed. Subsequent
SDK readback verified correct parent/reference chains, absent replaced drafts, both
terminal deliveries and exactly one recipient copy of each reply. Next diagnostics
reported zero compilation, configuration or session errors. Screenshots are retained
outside Git. The maintainer has now deferred UI work and screenshot publication
for the platform/SDK architecture phase; see the [integration report](main-integration.md).

The query checkpoint adds bounded header/boolean/thread predicates, anchors and
signed positions. Result-reference batches and request-level createdIds are exposed
without discarding partial or implicit responses. Independent exact-source engine
checks passed54 cases at dfbf2d8,61 at9c3b1da and67 atae3dd3a. The app's first-page
SDK view batches seven reads into one request and uses whole-thread unread/starred
predicates; an older member's flags cannot disappear behind a seen/unstarred newest
representative. Real SDK coverage verifies both mixed-member and cleared flags,
plus reverse folder creation dependencies through returned creation bindings.

The assigned91c02ac review caught that aggregate-cue issue; the fix uses actual
engine query semantics and accessible read/star labels. The actual browser showed
the older root's unread/star state on the collapsed Sent row while the newest member
remained seen/unstarred, and canonical SDK readback confirmed the state. Query/read
batches are not claimed to be atomic snapshots or measured scale benchmarks.

Architecture steering keeps the SDK as Kurrier's stable product contract. Existing
JMAP calls stay where they fit; focused native operations may be added for concrete
workflow/streaming needs, always over the same engine/kernel/permissions. Completing
every external-client RFC detail does not gate the isolated SES/S3 product slice.
The remaining compatibility scope stays explicit in the coverage matrix.
SES/S3 now has its own [qualified isolated development journey](provider-transition.md)
under [issue6](https://github.com/krokhale/kurriermail-platform/issues/6). Native
PostgreSQL protocol parity, full conformance and production deployment remain open.
The [reviewed stack integration](main-integration.md) reconciles the feature-branch
merges with main under the maintainer's authorization to merge qualified work.

The [MIME checkpoint](evidence/mime-integration.json) adds bounded structure reads
and exact decoded attachment downloads with real SDK/S3/browser qualification.
The [copy checkpoint](evidence/copy-integration.json) adds typed cross-account copy,
separate guarded cleanup and exact stable-intent replay. A denied cleanup retains
committed target IDs; a grant-denied exact pending replay by an active actor privately
terminates cleanup without returning mail metadata. Copies reuse immutable bytes,
and source/target access remains engine-owned. No copy UI or external-client
authentication qualification is implied. The engine coverage matrix continues to
track the remaining standard methods, header/MIME creation semantics and search.

The [Email/parse checkpoint](evidence/parse-integration.json) adds read-only
interpretation of raw, private-upload and nested message blobs, with null mailbox
identity and origin-bound derived parts. Independent engine review and the actual
SDK/S3 journey cover privacy, current access, exact downloads and no mailbox-state
changes from parsing. The hosted parser also accepts large opaque encoded EML
attachments consistently through import, ordinary reads and canonical part
downloads. Existing native recursive guard semantics remain unchanged.

The [canonical header checkpoint](evidence/header-integration.json) implements
seven parsed forms and ordered Raw fields across Get, Parse and each MIME node.
The server SDK exposes explicit tagged root projections, preserving exact keys,
last/all/null semantics and leap dates without a TypeScript decoder or fake Email.
Independent review and real SDK/S3 qualification caught and fixed valid Message-ID
CFWS, known resent-field validation, MIME language tags, leading Q escapes and
group boundaries; the original failures remain attributed. Current source access,
unchanged cache/state/bytes and all seven prior SES outcomes are verified with no
new sends. Convenience-cache version/rebuild/query/state semantics, full bodies,
MIME creation/search and the remaining standard Mail gates stay in the matrix.

The [body-cache policy](body-cache-qualification.md) omits four derived body fields
from hosted persistence while preserving canonical MIME, preview/attachment flags,
header conveniences, IDs and change states. Independent review and actual phased
SDK/S3 qualification pass; operator compaction touches only the two newly prepared
synthetic scopes, with all prior provider proofs unchanged and no sends. This is
a storage policy, not canonical convenience-cache reconstruction or a new Mail
capability. It adds no product/SDK maintenance endpoint.

The [guarded mailbox SDK](evidence/mailbox-integration.json) adds typed creation,
rename/reparent and empty-folder deletion over existing Mailbox/set. It preserves
partial results, requires a frozen state guard and never retries writes. Independent
source review and the actual shared-account SDK/S3 journey pass, including current
readonly/revoked access, hierarchy/deletion guards, durable changes and stable raw
message bytes. Subscription/order/role writes and recursive message deletion remain
outside this facade; no engine, UI, store or capability was added.

The [guarded bulk-message SDK](message-mutations-sdk.md) exposes update and permanent
deletion with complete per-ID partial results over existing Email/set. It requires
a frozen state guard and validates supported flag/membership patches without
automatic retries. The real shared-account SDK/S3 journey verifies stable IDs and
bytes, shared flags, stale/read-only/revoked denials and deletion tombstones; all
seven provider proofs remain unchanged with no sends. Draft creation and
cross-account copy retain their separate contracts.

The later update/destroy boundary refinement gives bulk writes and the existing
single-update facade one complete result owner, UTF-8 state bounds and count
preflight. Shared Import validators and vendor draft replay remain unchanged.
Owning and independent 137-fixture/type checks, independent engine review and the
new no-send SDK/S3 journey pass. [Evidence](evidence/message-set-integration.json)
records the diagnostic correction, source-review fixture repair and complete
preservation of existing rows and all seven provider records. Original engine lineage is merged
through main; linked PR reports track final SDK lineage review, readiness and merge
outcomes. The earlier facade evidence stays distinct.

The [identity/submission read facades](submission-reads-sdk.md) preserve account,
state and missing-ID results, validating complete explicit-ID bindings while the
existing convenience methods keep their return shapes. Current Identity Modify
and Submission Read permissions/count limits remain explicit. No new submission,
pagination, changes or push support is inferred from these reads.

The [canonical cache and local reply-context slice](reply-context-sdk.md) adds
versioned canonical convenience fields without changing frozen thread/provider
facts. Independent review and phased SDK/S3 qualification cover default-only
upgrade, mixed provenance, explicit two-account reconstruction, Email-only change
records, semantic Date sorting and preserved raw/part bytes. The SDK maps the
optional parent-ID context through prepare/save/reload with capability gates and
frozen retry inputs. All seven prior SES proofs remain unchanged with zero sends.
UI wiring, broader reconstruction, remote normalization and complete Mail
conformance remain open.

The [bounded Get checkpoint](mail-read-bindings-sdk.md) validates method-specific
arguments, defaults, counts and complete ID partitions across existing reads.
Raw Email/Thread null-all discovery is bounded and returns a conservative initial
state; current permissions and source integrity are rechecked after object work.
Typed helpers retain their signatures and explicit metadata/MIME projections,
with no automatic splitting or retries. Independent engine checks and an actual
SDK/S3 read journey pass; all seven earlier SES proofs remain unchanged without
new sends. Identity's total-authorized cap, the body-preview cap and represented
JSON-number precision remain explicit preview limits.

The [mailbox query checkpoint](mailbox-query-sdk.md) completes the existing folder
query path with bounded filters, independent hierarchy rules and stable windows.
The SDK exposes query envelopes and a single-request query/Get page without
automatic pagination or an atomic-snapshot claim. Independent source/runtime
checks and the actual105-folder SDK/S3 journey pass, including guarded hierarchy
changes, missing selections, current permissions and unchanged message bytes.
All seven earlier SES proofs remain equal with zero sends. Constant subscription/
sort-order values, capacity limits, explicit query resync and the parent creation-
reference gap remain preview boundaries.

## Changes response boundary

The [changes SDK contract](mail-changes-sdk.md) refines the existing three durable
changes methods without another journal, cursor parser or transport. Account and
old cursor bind exactly, returned lifecycle entry counts are bounded, and allowed
cross-list overlaps remain intact. Mailbox count metadata is retained separately.
Author/peer105 SDK fixtures, independent79Rust/117HTTP/explicitPG checks, actual
SDK/S3 reconciliation and the separate seven-record read-only proof pass with
[exact attribution](evidence/mail-changes-integration.json). The local restart
preserved all existing tables and migration history; zero sends or maintenance
occurred. Existing standard Mail/external-client limitations remain.

## Import boundary

The [import SDK boundary](mail-import-sdk.md) binds complete per-key outcomes,
keeps valid partial results and rejects precision-losing input dates without
rewriting strings. It reuses the existing method/capability path and has no replay
token or automatic retry. The matching engine review,114 SDK fixtures and actual
no-send SDK/S3 journey pass. The preserving restart retained all existing records
and all7 provider proofs; [public evidence](evidence/mail-import-integration.json)
records exact revisions and separately attributed checks. Linked PR reports
record final readiness and merge outcomes.

## Copy date precision

The [Copy-only timestamp correction](copy-date-precision-sdk.md) checks original
fractional digits before storage precision can be lost, preserving exact zero
tails, frozen input and historical receipt behavior. Independent source review,
116 SDK fixtures and actual no-send SDK/S3 qualification pass. All existing rows
and seven provider proofs remain unchanged; [evidence](evidence/copy-date-integration.json)
separates scoped checks from reused broad coverage. Linked PR reports record final
readiness and merge outcomes.

## Email query boundary

The [query SDK boundary](mail-query-sdk.md) gives existing queryMessages and all
three mailbox-page queries one result authority. It binds canonical unique IDs,
opaque states, safe windows/limits/totals and complete Get partitions while keeping
query ordering, legitimate missing selections and independent states. Owning130
SDK fixtures/types, independent engine review and actual no-send SDK/S3 pass.
[Evidence](evidence/mail-query-integration.json) records preserved rows and all7
provider proofs. The original engine lineage is merged through main; linked PR
reports track final SDK lineage review, readiness and merge outcomes. No new search, storage, schema
or query-history feature is selected.
