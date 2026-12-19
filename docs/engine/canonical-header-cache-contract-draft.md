# Canonical header-cache v2 — contract draft

**For joint agreement, not implementation approval.** Based on reviewed main
`12b8214`. The [proposal](canonical-header-cache-proposal.md) and issue5 discussion
precede this draft. No migration9, runtime change, existing-account reconstruction
or deployment is selected by this document. The existing schema8 fixture stays put.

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
facts. Metadata-only copies clone honest format/facts, assign target-local grouping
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
null pair; otherwise both tuple components are required. Leap nanoseconds above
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

A versioned trigger/check validates the expression on every relevant INSERT or
UPDATE. Old INSERTs omit the stamp and fail. An old UPDATE on an existing format2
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
New raw INSERT2 accepts the validated owning-kernel facts; SQL does not read MIME.

## Date ordering and states

The tuple is `(DateTime.timestamp(), timestamp_subsec_nanos())` from the canonical
Date using the pinned library. A private chrono0.4.46 probe verifies normal59 <
leap60 < next00, offset-equivalent leap values and negative epochs. Keep the wire
string unchanged. Legacy0/1 cached UTC-second values use a bounded PG-only safe
compatibility key, returning null on invalid input rather than throwing a whole
query; exact expression/calendar bounds remain to be frozen.

Order both tuple components in the requested direction, preserving ASC NULLS FIRST,
DESC NULLS LAST and the existing final UUID tie. Use a new Email/query state-policy
version for the comparator/preview transition; do not silently present a changed
ordering under the old queryState. Per-row visible repairs atomically append Email
changes and advance normal query invalidation. Compare actual old/new observable
conveniences including absent/default values. Equal-view fact/version-only stamps
emit no invented Email update. Thread/Mailbox properties remain unchanged, so do
not invent their change records or regroup threads.

## Optional local reply context

Proposed vendor draft input: `kurrierReplyContext: {parentEmailId}` or null. Omission
on a new draft means none; omission on replacement may inherit its verified stored
context. Explicit null clears it for the new replacement. prepareReply may return
the parent input alongside existing fields. Feature discovery must gate this
extension; no signed context token or client-supplied thread ID.

On first acceptance, the parent must be readable in the same account under current
grants and still exist. Require exact ancestry matching the existing prepareReply
calculation (including its supported typed-ID filtering and100-ID bound), and
compare the normalized canonical/NFC base subject. If it matches, the new draft
may prefer the parent's live thread. Actual subject edits fork normally. Context
can be valid with empty ancestry when the source has no supported Message-ID;
never invent an ID or References parent.

Persist a bounded server-derived context with version1, parent Email/thread IDs,
source hash/size and canonical base-subject hash. Do not persist another full header
cache. Recheck source/ancestry/subject before publication after object/CPU work.
The original source cannot be retargeted between the initial read and final commit.
Current Modify/Send-as/Read still gate every mutation; the context grants nothing.

Ordinary same-subject replacements keep their existing draft thread as today.
Inherited context survives reload/subject edits only while the replacement echoes
its trusted prior draft ancestry. Matching the original base subject again may
prefer the still-live original parent thread; altered ancestry clears inherited
preference unless a fresh explicit context validates. A missing/dead/mismatched
parent cannot resurrect a thread or create a fabricated association. Preserve the
frozen draft MIME ID through every replacement. Cross-account copies clear context;
raw imports/deliveries do not synthesize it from headers. Sent may retain provenance;
keywords/folder changes must not violate context immutability.

Completed mutation replay returns its stored metadata after current account
permission checks; it must not regenerate the request or retarget grouping because
the parent later changed/deleted. New intents/replacements perform the applicable
context checks. Exact stale-context error and inherited-parent deletion behavior
still need final agreement before this extension is frozen.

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

Candidate UUID pass cursor avoids a poison row starving later items. Process raw
I/O/CPU outside long locks under the owned cancellation lease. In each short per-row
transaction, recheck scope/id/account/hash/size/format and old cache/fact fingerprint
before patching just selected fields/columns. Deletion/source changes or a competing
repair cannot be overwritten by an old prepared result. Current flags/unknown JSON
survive. Commit any visible Email change atomically with its repair.

Initial proposed work budget is16MiB validated source and64MiB shared interpreted/
formatted work. Exact item limit needs an interface check: the current object port
bounds each whole read to16MiB, not a caller's remaining byte allowance. A strict
aggregate I/O bound may initially require one distinct raw load per invocation,
or a separately agreed bounded-read extension; do not claim10 arbitrary loads fit
that bound merely because cached sizes are normally accurate. Do not advance the
cursor over an item not attempted because of budget. Final limits/output/error
names remain draft until this is resolved.

Report finite attempted/repaired/viewChanged/skipped/unresolved counts, last
attempted UUID/pass cursor, stop reason and an independent whole-scope remaining
count. Only reconciled remaining0 permits complete. A pass end with unresolved
items is not complete; caller explicitly restarts/reconciles. Legacy copies can
regrow eligibility. No boot backfill, hidden apply loop, response replay journal
or fake successful canonical values for missing/corrupt sources.

Required qualification includes stale UPDATE-on-v2 refusal despite version2,
frozen-fact replacement refusal despite a new fingerprint, format0 keyword-only
success, body-cache CLI compatibility, source/lease/crash/cursor/budget races,
canonical Get/Parse/query/reply equality, no-ID parent/local Unicode context,
MIME-ID replacement/reload stability, remote limitation fixtures and the seven
prior provider proofs with zero sends. New synthetic scopes only. No schema/runtime
implementation starts until exact names/expressions/limits/errors and the reply
context edge cases above are jointly agreed and recorded on issue5.
