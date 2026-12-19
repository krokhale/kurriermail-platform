# Canonical header convenience cache — design proposal

Selected **design only**, after the body-cache policy and SDK qualification merged
into main `e3301b0`. This document approves no schema9, runtime change, backfill,
service restart or production operation. The engine and application leads must
agree the exact version, grouping, query/state and operator contract in issue5
before implementation. The four-key [body-cache policy](body-cache-maintenance.md)
is complete and remains independent.

## Problem and observed dependencies

Explicit [header projections](header-projections-contract.md) already implement
last-instance parsing, the agreed RFC forms and NFC. Persisted conveniences still
come from the legacy first-instance `parsed_headers` helper. Thus canonical
selectors and convenience values can disagree for duplicate/encoded/obsolete
headers. Changing the JSON directly would also change operational consumers:

| Consumer | Current dependency |
| --- | --- |
| `content::parsed_headers` | Subject, addresses, ancestry and Date cached at ingestion |
| Get/summary/query | PG-only conveniences, attachment boolean/preview, filters and sentAt order |
| `threads::prepare_reply` | Cached recipient/subject/reference chain |
| `threads::assign_thread` | Subject namespace and ordered reference/Message-ID hints |
| `compose` replacement | Cached normalized-subject comparison for preferred thread |
| `provider_threads` | Live cached subject qualifies an observed SES token against an accepted attempt |
| Cross-account copy | Metadata-only clone; canonical object is deliberately not loaded |
| Submission | Immutable accepted bytes/identity snapshots; operational parsing shares helpers with cache construction |

These dependencies were inspected in the checked source; they are not a reason
to keep two complete mail stores or to decode raw messages during list queries.

## Recommended boundary

Use the existing canonical header codec for a versioned **read projection** of
subject/from/to/cc/bcc/replyTo/sender/messageId/inReplyTo/references/sentAt. Get,
summary, query, reply preparation and Parse should agree on the declared canonical
forms/defaults. Parse remains read-only. Explicit header selectors retain their
existing wire spelling, last/all/null and budget rules. Reuse the codec rather
than adding another decoder or changing canonical MIME bytes.

Keep preview, hasAttachment, body-value limits, part IDs and body decomposition
outside this slice. The four omitted cache keys stay omitted. Unknown retained
metadata stays intact. Lists/queries remain PG-only; an unfinished row must not
silently trigger S3 reads. The current SDK schemas already permit nullable header
conveniences; audit UI/helper consumers before choosing exact missing-field rules.

Separate the mutable display/query projection from facts used to preserve history.
Do not rewrite published Email/thread/blob/part IDs, existing thread-key bindings,
accepted submission bytes/identities/provider receipts or an existing provider
configuration fingerprint. Header values and references are never access authority.
All current tenant/grant enforcement remains in the existing kernel.

## Proposed representation, not an agreed migration

Prefer a small projection-format column plus only the historical facts actually
needed, rather than a second full legacy JSON cache. Start by freezing the subject
namespace used by live-thread/provider checks before overwriting cached subject.
An ordered hash-hint snapshot is justified only if the chosen metadata-copy or
thread contract needs the original ancestry after reconstruction. Avoid adding
such a snapshot merely for symmetry. Keep technical tags outside the returned
Email JSON; no internal version key should leak through default Get.

A version must distinguish existing legacy rows, canonical writes and an old
writer that omitted the new fields. A default/check sentinel can reject old
INSERTs without pretending PostgreSQL decodes RFC headers. Exact types/defaults/
constraints and deployment ordering still need agreement. Adding a constant
version is not permission to rewrite existing JSON during migration.

Preserve metadata-only copy, including unreadable-MIME/raw recovery. A copy of a
legacy source must retain an honest legacy version unless canonical metadata is
already available; it cannot claim reconstruction without reading bytes. Its new
target-local grouping policy must be explicit and must not copy a source thread
ID or access grant. Existing copy/draft mutation receipts stay immutable and replay
through current permissions. No replay may regenerate a completed request from
newly reconstructed display values.

Legacy copies can reintroduce legacy-format eligibility while mixed versions
exist. Do not reuse the body-cache policy's monotonic-progress promise. Eventual
standard Mail requires a declared whole-account/global readiness policy and a
compatible-writer fence, including inactive data that may later be reactivated.
For this staged preview, recommend honest mixed-version rows while reconstruction
is incomplete; advertise no new standard capability from a partial sweep.

## Grouping and accepted-job decisions

The narrow safe default is to keep existing grouping/proof behavior stable while
changing the read projection. Provider alias guards must use frozen historical
namespace facts, not a mutable displayed subject. Keep first binding/live-thread
rules and the proof-late limitation; never fabricate aliases or merge old groups.

Before code, choose how new imports, new copies and draft replacements use legacy
versus canonical ancestry/subject. A canonical NFC/last-instance value can differ
from the namespace that originally assigned a historical Email. Prepared replies
can expose that distinction. State the historical split/preferred-thread policy
and test it; do not hide it with a destructive regroup or invented References.

Operational sender validation must remain bound to immutable accepted bytes and
identity intent. Do not replace a shared parser helper globally and accidentally
make an already accepted job fail or choose different recipients. Decide whether
the stable validation helper remains separate or accepted jobs need explicit
parsing-policy provenance. A cache version alone does not settle this question.

## Query and change semantics

Every reconstructed row has a precise raw id/account/hash/size association and
format provenance. Changed visible conveniences can alter Get, prepared reply,
query matches and sort order. Commit their Email changes/query invalidation in
the same transaction; do not suppress them merely because the raw object is
unchanged. A storage/version/fact-only stamp with an identical observable view
need not create a false mail update. Define comparison against the actual old
view, including absent/default values.

Thread membership and mailbox counts stay stable unless an actual selected field
requires otherwise; no automatic regroup is selected. Mailbox/Thread notifications
must not be invented when their properties do not change. Use existing durable
change counters and reconnect hints rather than a separate change channel.

Canonical Date output can retain offsets/leap seconds, whereas the old cache uses
UTC seconds. Lexical sorting of arbitrary offset strings is insufficient. Agree a
validated semantic sort key and deterministic ties, preserving canonical output
strings. Test equivalent offsets, absent/invalid dates and the valid leap case
before choosing a representation or index. Measure PG query plans first.

## Controlled reconstruction boundary

Reuse the explicit operator/scope and existing object-store interfaces. Preview
counts versions/readiness read-only without bootstrapping a Kernel or migrating.
Apply needs the configured existing backend identity and canonical raw bytes;
it is not a new web/management content permission or a storage retarget.

Read/parse outside long database locks, with bounded object/CPU work and the
existing owned cancellation lease. Before committing, recheck scope plus source
id/account/hash/size/version and any captured old-cache/fact fingerprint. Preserve
unknown JSON and concurrent flag changes; patch only selected conveniences/facts.
A deletion, source change or intervening reconstruction cannot be overwritten by
an old prepared result. No raw-object mutation or resurrection.

Agree finite per-call bounds, failure/skip/progress and mixed-version completion
before implementing the command. Missing/corrupt/unparsable sources stay explicitly
unresolved; do not fabricate canonical values or mark them complete. Handle failed
items without indefinitely starving later healthy rows. Eligibility/version is
useful durable evidence, but any cursor/pass must reconcile earlier skipped/newly
created legacy rows before claiming completion. No silent boot-time live backfill.

Qualification uses new synthetic scopes and the existing independent-review/SDK
before-after pattern. Include duplicate/absent/encoded/CFWS/group headers, canonical
Get/Parse/query/reply equality, body-cache omission, metadata-only legacy copy,
source/grant/cancellation races, crash/retry, immutable thread/provider facts and
accepted jobs. Preserve the seven provider proofs with zero sends unless a new
transport test is separately selected. Production remains unselected.

The next step is joint agreement on the representation and the four semantic
choices above, then a frozen contract/issue record. This proposal deliberately
contains no executable SQL, endpoint or completed-implementation claim.
