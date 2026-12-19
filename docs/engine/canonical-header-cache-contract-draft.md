# Canonical header-cache v2 — agreed contract

**Agreed by the engine and application leads on 19 December 2026.** Based on reviewed
main `1c3df699`. The [proposal](canonical-header-cache-proposal.md) and issue5
discussion precede this contract. Schema9, owning runtime changes, scoped operator
and the qualification below are selected. Record this frozen revision in issue5
before implementation. The filename preserves existing proposal links. No production
deployment or existing-account reconstruction is selected. The schema8 development
fixture stays put until an independently reviewed, coordinated preservation upgrade;
only newly agreed synthetic qualification scopes may then be reconstructed.

## Read projection and operational facts

Use the existing canonical codec, including its last-instance/null/NFC rules, for
exactly these11 stored conveniences:

```text
subject from to cc bcc replyTo sender messageId inReplyTo references sentAt
```

Missing subject stays null, identical to `header:Subject:asText`; sentAt keeps the
canonical `header:Date:asDate` string including its offset/leap representation.
Get/summary/query/prepareReply use the stored projection; Parse derives the same
forms directly from its authorized bytes. No per-row raw fallback in lists/queries.
Version0/1 remain honest legacy projections until explicit reconstruction; this is
a mixed preview, not a standard-Mail claim.

Preserve preview, hasAttachment, unknown JSON, four-key body omission, MIME/part
IDs, canonical bytes and current grant enforcement. Do not replace the legacy
operational parser used by submission validation/accepted jobs globally.

Frozen facts v1 are a typed JSON object with exactly:

```text
{ version:1,
  subjectHash:<64 lowercase hex>,
  orderedMessageHashes:[<64 lowercase hex>...],
  draftMessageId:<valid v1 modern Message-ID or null> }
```

Derive subjectHash with existing `engine_thread_subject`, preserving the current
ASCII-prefix/whitespace and Unicode-sensitive policy. Collect valid v1 IDs in
references, inReplyTo, messageId order, at most100 valid entries per field, retaining
ordering/duplicates before hashing (maximum300). Preserve the draft MIME ID
selection used by current replacement: the first cached messageId element if it
is a valid v1 ID, otherwise null. This matches current behavior even on an unusual
legacy array with an invalid first entry; do not silently substitute a later ID.

New raw writes calculate canonical read fields plus these unchanged operational
facts. Reconstruction uses the bounded canonical ROOT-header path, never full
MIME/body decoding: a valid root header over malformed known-CTE body data remains
repairable. Full MIME/Parse can still reject that body and raw recovery stays exact.
Metadata-only copies clone honest format/facts, assign target-local grouping
from facts and clear any source-account reply context. They never copy a thread ID
or grant. A source0 copy derives/stamps v1 facts from its locked legacy metadata,
without object I/O; its target is format1. Copies from format2 retain format2.
Existing keys/Email/thread IDs are never rebuilt or reassigned.

## Proposed schema and fingerprint

Proposed `engine_emails` columns (names for agreement):

| Column | Proposed representation |
| --- | --- |
| `header_cache_format` | smallint NOT NULL DEFAULT0, values0/1/2 |
| `header_operational_facts` | nullable JSONB frozen facts v1 |
| `sent_at_sort_seconds` | nullable bigint UTC seconds |
| `sent_at_sort_nanos` | nullable integer0..1,999,999,999 |
| `reply_parent_context` | nullable server-derived context below |
| `header_cache_fingerprint` | nullable32-byte PostgreSQL-computed value |

Format0 is only preexisting unstamped data. Migration adds columns/constraints/
versioned functions/trigger without rewriting existing rows or cached JSON. New
INSERT0 is rejected. Format1 is an explicitly stamped legacy copy; format2 is a
canonical read projection. Formats1/2 require valid frozen facts and fingerprint;
format1 has no canonical date tuple or reply context. A format2 null sentAt has a
null pair; otherwise both tuple components are required. Canonical wire Date and tuple are derived
together by the ONE existing Rust codec/library. PostgreSQL checks only shapes,
null pairs, scalar ranges, leap placement, immutability and fingerprint equality;
it does not implement a second canonical RFC date decoder. Leap nanoseconds above
999,999,999 require the represented second-of-minute59, including negative epochs.

Define one PostgreSQL fingerprint function, not a parallel Rust serializer/hash.
Its input is a version-tagged JSONB array in this exact order:

```text
["kurriermail/header-cache/v2",
 id, account_id, blob_hash, size, thread_id, header_cache_format,
 fixedConvenienceSlice(parsed), header_operational_facts,
 sent_at_sort_seconds, sent_at_sort_nanos, reply_parent_context]
```

`fixedConvenienceSlice` keeps only the11 named keys and preserves absent versus
present-null. PostgreSQL computes SHA256 of its own `jsonb_send` value. The owning
INSERT/reconstruction SQL supplies that expression explicitly; PostgreSQL must not
automatically refresh a stale caller fingerprint. This is a data-integrity/write-
compatibility check, not an Auth credential or proof of RFC parsing.

A versioned owning trigger validates the expression on INSERT and UPDATE OF
parsed/format/facts/source association/date/context/fingerprint columns only.
Do not put fingerprint or JSON-slice work in a table CHECK: Seen/star keyword-only
updates must not invoke it or decompress old parsed values for this new fence.
Keep only cheap scalar format/null/range/length CHECKs; JSON shape and consistency
belong in the column-scoped trigger. Existing parsed-object CHECK costs remain
separate; this does not claim every historical TOAST access disappears.
Old INSERTs omit the stamp and fail. An old UPDATE on an existing format2
row cannot replace canonical conveniences while retaining its old fingerprint.
Body-cache key removal and unrelated/unknown JSON preservation do not change the
fixed slice, so the schema8 storage-only maintenance operation remains compatible.
Old keyword-only writes stay allowed. Unstamped format0 updates may not change
meaningful conveniences/source association while remaining0; storage-only body
omission with an unchanged read slice is allowed.

Independently of any supplied fingerprint, stamped operational facts and reply
context are immutable for that logical Email. For a first0→2 reconstruction,
require the exact facts derived from OLD legacy metadata through one versioned
v1 derivation, preserving the current ID validator/filter/order/limit. Recompute
from OLD in SQL before patching; no caller fingerprint authorizes arbitrary facts.
No down-version2→1/0. Format1→2 preserves its already-stamped facts/context.
Reconstruction selects only0/1. The owning kernel has no canonical2 header-rewrite
operation in this slice; changing the canonical decoder later requires a new
projection-format/repair contract. Same-format stamped header/tuple changes are
rejected even with a recomputed fingerprint; body omission/unknown JSON stay
allowed. This makes canonical2 parent subject/ancestry stable while the user edits.
Source associations and published thread IDs remain immutable; direct repairs
need their own selected migration, not a cache-stamp bypass.
New raw INSERT2 accepts the validated owning-kernel facts; SQL does not read MIME.

## Date ordering and states

The tuple is `(DateTime.timestamp(), timestamp_subsec_nanos())` from the canonical
Date using the pinned library. A private chrono0.4.46 probe verifies normal59 <
leap60 < next00, offset-equivalent leap values and negative epochs. Keep the wire
string unchanged. Legacy0/1 cached UTC-second values use
`engine_legacy_sent_at_seconds_v1(parsed->'sentAt')`
and nanos0 when the result is nonnull, otherwise a null pair. The compatibility
function is SQL STABLE/STRICT/PARALLEL SAFE, with this exact guarded expression:

```sql
SELECT CASE WHEN jsonb_typeof(value)='string' AND octet_length(value #>> '{}')=20 THEN
 CASE WHEN value #>> '{}' ~ '^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9]Z$'
 AND substring(value #>> '{}',1,4) BETWEEN '0001' AND '9999' THEN
 CASE WHEN pg_input_is_valid(value #>> '{}','timestamp with time zone')
 THEN extract(epoch FROM (value #>> '{}')::timestamptz)::bigint ELSE NULL END
 ELSE NULL END ELSE NULL END
```

It accepts exactly20-byte UTC whole-second strings in years0001..9999; no offsets,
fractions, leap60, lowercase suffix, relative/time-dependent words or malformed
calendar/type values. It never casts unless `pg_input_is_valid` succeeds. A fresh
PG18.6 probe passes40 cases across UTC/ISO-MDY and Pacific/Auckland/SQL-DMY,
including negative epochs and min/max years. This is a private disposable function
probe, not an applied migration or engine implementation.

Order both tuple components in the requested direction, preserving ASC NULLS FIRST,
DESC NULLS LAST and the existing final UUID tie. Use a new Email/query state-policy
version for the comparator/preview transition; do not silently present a changed
ordering under the old queryState. Per-row visible repairs atomically append Email
changes and advance normal query invalidation. Compare actual old/new observable
conveniences including absent/default values. Equal-view fact/version-only stamps
emit no invented Email update. Thread/Mailbox properties remain unchanged, so do
not invent their change records or regroup threads.
An unusual legacy cache can already have the exact canonical offset/leap Date
string while its bounded legacy effective sort tuple is null. A changed effective
tuple is query-observable: count it in viewChangedRows and atomically emit the
Email update/query invalidation even when the eleven wire fields are equal.
Only equal fields AND equal effective tuple qualify as a pure event-free stamp.

## Optional local reply context

Proposed vendor draft input is the per-created-Email property
`Email/set.create[creationId].kurrierReplyContext: {parentEmailId}` or null, not a
top-level set argument. Fresh explicit context is supported
only for a canonical2 parent, so the PG-only prepared view and validated ancestry
agree. prepareReply returns context null for legacy0/1; it adds no hidden raw I/O.
A direct new explicit0/1 context returns invalidReplyContext. Reconstruction0/1→2
makes context available on the next preparation.
Omission on a new draft means none; omission on replacement may inherit its verified stored
context. Explicit null clears it for the new replacement; ordinary headers may still
group naturally, so clearing context is not a forced-fork command. prepareReply may return
the parent input alongside existing fields under the nullable result property
`kurrierReplyContext`. Older-engine responses may omit it. Preview feature
`replyParentContext` gates this extension. Any explicit draft property, including
null, requires that feature and the preview capability in `using`, even if standard
Mail is advertised later. Omission keeps existing client inheritance and digest
semantics and does not require the new feature. SDK public inputs may call the
field `replyContext` and map it to this exact wire spelling. No signed context
token or client-supplied thread ID.

Add explicit Email/get projection `kurrierReplyContext`, returning only
`{parentEmailId}` or null, bound to the requested Email ID. Return nonnull only for
a draft with stored context and a currently accessible matching same-account
parent/source association. A deleted/inaccessible parent yields null without
exposing stored thread/hash facts. Omission from properties does not force this
extra projection into existing Get/summary results. A typed SDK reload helper
can request id+this property; omission versus explicit null on save stays distinct.
Default Email/get excludes the vendor context property.

On first acceptance, the canonical2 parent must be readable in the same account
under current grants and still exist. Require exact ancestry matching the existing prepareReply
calculation (including its supported typed-ID filtering and100-ID bound), and
compare the normalized canonical/NFC base subject. If it matches, the new draft
may prefer the parent's live thread. A subject edit alone is valid context and
retains provenance but forks without parent preference, so editing back may
rejoin its still-live parent. It is not invalidReplyContext merely for differing
subject. Ancestry/source/account/version mismatches remain errors. Context
can be valid with empty ancestry when the source has no supported Message-ID;
never invent an ID or References parent.

Persist exactly this bounded, immutable server-derived JSON context:
`{version:1,parentEmailId,parentThreadId,parentBlobHash,parentSize,parentSubjectHash}`.
IDs are canonical UUIDs, hashes lowercase64-hex and parentSize0..16MiB; no private
credential or second header cache. The parent association is not a restrictive
foreign key: deleting the parent must remain possible and inheritance has an
explicit fallback. Do not persist another full header
cache. Recheck source/ancestry/subject before publication after object/CPU work.
The original source cannot be retargeted between the initial read and final commit.
Current Modify/Send-as/Read still gate every mutation; the context grants nothing.

For context preference AND ordinary same-subject replacement, compare the
existing subject normalizer after NFC: `engine_thread_subject(NFC(subject))`.
This is a comparison key only; it does not rewrite frozen v1 namespace hashes or
existing thread keys. Thus a purely composed/decomposed input does not falsely
fork a draft whose read subject was corrected to NFC. Actual different keys fork.
Ordinary same-subject replacements keep their existing draft thread as today.
Inherited context survives reload/subject edits only while the replacement echoes
its trusted prior draft ancestry. Matching the original base subject again may
prefer the still-live original parent thread; altered ancestry clears the stored
context on the new replacement unless a fresh explicit context validates. There
is no hidden disabled-preference marker.
A new explicitly supplied deleted/foreign/inaccessible/mismatched parent returns
finite `notCreated[creationId].type = invalidReplyContext`, with no new draft or
replacement deletion. Account/grant errors still precede parent lookup; this item
error discloses no foreign parent data. An inherited deleted parent may preserve
its current draft thread on unchanged subject+ancestry; edited subject forks
without dead-parent preference. A missing/dead/mismatched parent cannot resurrect
a thread or create a fabricated association. Preserve the frozen draft MIME ID through every replacement. Cross-account copies clear context;
raw imports/deliveries do not synthesize it from headers. Sent may retain provenance;
keywords/folder changes must not violate context immutability.

Completed mutation replay returns its stored metadata after current account
permission checks; it must not regenerate the request or retarget grouping because
the parent later changed/deleted. New intents/replacements perform the applicable
context checks. An explicit context that changes between the first read and final
publication gets
the same invalidReplyContext item result. Inherited context takes the non-destructive
fallback above. Unsuccessful context validation is not a completed success receipt;
existing successful UUID replay stays fixed. The optional field, null and omission
are included in the original request digest, with no live-field regeneration.
Reloaded snapshots remain frozen per intent; changing/clearing context starts a
new intent. No automatic retry is added.

This is a **local** compatibility bridge only. A canonical NFC/last-subject reply
can still miss a remote receiver's v1 namespace, for historical AND future raw
messages with differing canonical/v1 subjects. No observed-token normalization
bridge, invented provider alias, rewritten References or old-group merge is added.
Keep that mixed/canonical-v1 remote limitation explicit; the seven existing proofs
are preserved, not generalized into full remote normalization conformance.

## Reconstruction operator draft

Separate proposed commands:

```text
hosted-header-cache preview --scope-file FILE
hosted-header-cache apply --scope-file FILE [--after UUID] [--limit N]
```

Use the same exact application/tenant/account scope and owner-only DBURL file as
body-cache maintenance. Preview is read-only/no migrations/Kernel/object startup;
report format0/1/2 counts, remaining0+1 and fence validity. Apply alone loads the
explicit existing object configuration, verifies its stored backend identity, and
starts no Auth/provider/HTTP workers. No storage retarget or object writes.

The optional after cursor is a canonical lowercase UUID, initially absent.
Candidate UUID pass cursor avoids a poison row starving later items. Process raw
I/O/CPU outside long locks under the owned cancellation lease. In each short per-row
transaction, recheck scope/id/account/hash/size/format and old cache/fact fingerprint
before patching just selected fields/columns. Deletion/source changes or a competing
repair cannot be overwritten by an old prepared result. Current flags/unknown JSON
survive. Commit any visible Email change atomically with its repair.

Initial limits:1..10 logical rows per call (default10), at most ONE authorized raw object load
(maximum16MiB under the existing port), and64MiB shared interpreted/formatted work.
Reuse that raw/header projection only for contiguous eligible rows with the same
hash in UUID pass order; every row association is independently checked/charged.
Do not skip a second-hash row to collect later same-hash rows or move the cursor
past it. Stop with sourceBudget/more. No object-port expansion or scale claim.
A missing/corrupt/header-invalid source counts attempted+unresolved and advances
its own UUID; a later healthy row can be reached on the next invocation/pass.
Do not advance over an item not attempted because of source/work budget.

Proposed apply receipt:

```text
{policy:"canonical-header-cache-v2",mode:"apply",scope,
 attemptedRows,committedRows,viewChangedRows,skipped:{changed,busy},
 unresolved:{missingSource,invalidSource,invalidHeaders,headerTooLarge},
 rawLoadsAttempted,validatedSourceBytes,workBytes,
 lastAttempted:UUID|null,nextAfter:UUID|null,
 remainingRows:integer|null,commitUncertain:boolean,
 stopReason:"batchLimit"|"sourceBudget"|"workBudget"|"passEnd"|"complete"|"error",
 outcome:"more"|"complete"|"error",errorCode:finiteCode|null}
```

Counts are per invocation, not durable cumulative progress. committedRows means
acknowledged commits only; viewChangedRows counts those acknowledged repairs with
visible changes. Each successful row commits separately, so a later failure cannot
roll back earlier repairs. Budget/item failures return ordinary more/complete with
an authoritative remaining count and exit0.

After attempting rows, any database/commit/final-count failure returns a finite
partial receipt, outcome:error/stopReason:error and a sanitized errorCode, plus
nonzero exit/stderr. remainingRows is null if unavailable: never guess complete.
A lost commit acknowledgement sets commitUncertain:true; committedRows is a known
lower bound, lastAttempted includes the uncertain row and nextAfter does not pass
it. The caller re-previews/resumes conservatively. Other post-progress DB errors
retain known acknowledged counts and cursor without an all-failed/no-write claim.
There is no response journal or automatic retry.

Preflight argument/file/scope/config/history/fence errors return nonzero sanitized
stderr with no receipt and no writes. Codes are invalidRequest, invalidScope,
unsupportedPolicy, storageMismatch or unavailable. The preview receipt is
policy/mode/scope/writeFenceActive, rowsByFormat{legacy0,legacy1,canonical2},
remainingRows=legacy0+legacy1; it reads no objects and predicts no visible repair
count. Recognize schema8 as alllegacy0 without migrating, and schema9 through exact
history/fence checks; unknown structural history is unsupportedPolicy.

Per-row source missing/integrity/root-header failures remain normal unresolved
counters, never raw diagnostics or fabricated stamps. Header-too-large refers to
this bounded root task; malformed body CTE alone is not a header failure. Source
bytes count validated payload, not network/protocol overhead. Receipts/logs expose
no raw header/body/filename/provider error. Scope/cursor IDs are operator-only.
Only reconciled remaining0 with no error/uncertain commit permits complete. A pass end with remainingRows>0
is not complete; caller explicitly restarts/reconciles. Legacy copies can
regrow eligibility. No boot backfill, hidden apply loop, response replay journal
or fake successful canonical values for missing/corrupt sources.

Required qualification includes a large-TOAST keyword-only update probe with
restricted-trigger/fingerprint call assertion or plan evidence, preserving the
hot Seen/star path; stale UPDATE-on-v2 refusal despite version2,
frozen-fact replacement refusal despite a new fingerprint, format0 keyword-only
success, body-cache CLI compatibility, source/lease/crash/cursor/budget races,
canonical Get/Parse/query/reply equality, legacy0→2 preparation transition, no-ID
parent/local Unicode context, MIME-ID replacement/reload stability, remote limitation fixtures and the seven
prior provider proofs with zero sends. Include a negative-epoch leap-position
constraint vector using normalized modulo, `((seconds % 60) + 60) % 60 = 59`.
New synthetic scopes only. These names, expressions, receipt and context semantics
are agreed; implementation starts only after recording this frozen revision on issue5.

## Function and equivalence appendix for agreement

Proposed versioned owning SQL signatures:

```text
engine_header_conveniences_v2(jsonb parsed) -> jsonb
engine_header_operational_facts_v1(jsonb parsed) -> jsonb
engine_legacy_sent_at_seconds_v1(jsonb value) -> bigint
engine_header_cache_fingerprint_v2(
  uuid id, uuid account, text blob_hash, bigint size, uuid thread,
  smallint format, jsonb parsed, jsonb facts,
  bigint seconds, integer nanos, jsonb context) -> bytea
engine_header_cache_guard_v2() -> trigger
trigger engine_emails_header_cache_v2
```

The conveniences function is JSON selection, not RFC decoding. Its exact slice is:

```sql
SELECT COALESCE(jsonb_object_agg(entry.key, entry.value), '{}'::jsonb)
FROM jsonb_each(parsed) AS entry
WHERE entry.key = ANY(ARRAY[
  'subject','from','to','cc','bcc','replyTo','sender',
  'messageId','inReplyTo','references','sentAt'
]);
```

The fingerprint expression is:

```sql
SELECT sha256(jsonb_send(jsonb_build_array(
  'kurriermail/header-cache/v2',
  id, account, blob_hash, size, thread, format,
  engine_header_conveniences_v2(parsed), facts, seconds, nanos, context
)));
```

Both are SQL IMMUTABLE/PARALLEL SAFE. Fingerprinting is deliberately **not STRICT**:
nullable facts/date/context must serialize as JSON null in the input array, not
turn the entire result into SQL null. It is used transiently for a legacy0 source
CAS even while its stored stamp remains null. The trigger checks raw object/shape
requirements before functions that require an object. No Rust JSON hash equivalent.

The v1 facts function follows the checked legacy Rust extraction, not the broader
canonical MessageIds decoder. Its parity vectors must include:

| Input | Required v1 behavior |
| --- | --- |
| `a.b+tag@example.invalid` | Valid dot-atom ID |
| `a@[x@y]` | Valid literal; split the first @, do not ban all later literal @ |
| `a@[x\\y]`, `a@[x]y]` | Invalid literal characters |
| `a..b@example.invalid`, `.a@example.invalid`, `@example.invalid` | Invalid atom |
| quoted local-part or non-ASCII ID | Canonical read may support it; v1 fact validator rejects |
| ID above998 ASCII bytes | Rejected before hashing |
| references/IRT/messageId arrays | Valid-filter then first100 per field, in that field order |
| duplicate valid IDs | Keep ordered hash duplicates as current assignment input |
| non-string entries/missing/non-array field | Ignore as the existing extraction does |
| non-string/null subject | Empty v1 subject input, not JSON `true`/number text |
| first messageId invalid, later valid | Later valid may enter grouping hints; draftMessageId remains null |
| pure composed/decomposed subject difference | Preserve distinct v1 namespace; NFC comparison only for local reply/replacement |

Raw INSERT2 derives facts from legacy grouping inputs calculated alongside the
canonical projection. Existing0 stamping derives and verifies facts from OLD
legacy cached JSON. Copy clones or derives those facts without loading raw MIME.
An implementation must test SQL/Rust parity, including domain literals and exact
filter-before-limit/first-element behavior, before calling this frozen.

The new restricted trigger validates facts/JSON shapes/fingerprint and immutable
stamped/source associations. Its UPDATE column list includes parsed, format,
facts, id/account/hash/size/thread, date tuple, context and fingerprint; not
keywords/ordinary memberships. No heavy JSON/hash CHECK is evaluated for hot flag
writes. The existing separate body-omission trigger and parsed-object constraint
are retained; measure their baseline costs separately.

Compatibility means the existing hosted-cache **operation from the new schema9
binary** remains usable. An old schema8 executable has an exact migration-history
fence and must reject schema9. Quiesce the owned old runtime before the selected
upgrade; no rolling/zero-downtime claim. Startup preservation compares every
preexisting column and migration1..8 checksum, validates new default0/null columns
and only the new migration9 row, and performs no stamp/backfill.

## Incremental facts footprint

A [disposable PG18.6/pglz measurement](evidence-header-facts-footprint-2026-12-19.json)
stores128 synthetic fact values for each cohort; it creates no product table/index
and changes no existing database or message. Hashes are distinct deterministic ID
hashes. The retained draft ID has a representative32-byte length, not its998-byte
maximum. These counts describe possible payloads, not their production frequency.

| Ordered hashes | JSONB value bytes/row | Stored value bytes/row | TOAST total,128rows |
| --- | ---: | ---: | ---: |
| 1 | 247 | 272 | 8,192 |
| 3 | 383 | 408 | 8,192 |
| 100 | 6,979 | 7,000 | 1,105,920 |
| 300 | 20,579 | 20,600 | 2,875,392 |

One/three hashes illustrate short ordinary chains;100/300 are high/worst-case
counts. Distinct hash lists are not strongly compressed in this sample. TOAST
allocation includes page/index overhead and is not the same as column size.
Format/fingerprint/date/context columns and canonical read metadata are additional.
Keep the agreed typed JSON representation; no binary/index/table redesign is
selected from this small sample. Header reconstruction may add metadata even
though the earlier body-omission policy reduced other payloads. No aggregate disk
shrink, production-capacity or throughput claim follows from this read repair.
