# JMAP completion plan

Baseline: `eeffa62e9fc98e2bc4d386848e25ab5745ac7ddc`. This is a source-checked
coverage inventory, not a conformance certificate. The hosted API advertises the
Kurriermail preview capability, not standard Mail/submission. Existing native
SQLite client evidence does not qualify these PostgreSQL API methods.

The implementation references [RFC8620](https://www.rfc-editor.org/rfc/rfc8620.html)
and [RFC8621](https://www.rfc-editor.org/rfc/rfc8621.html). Each partial row needs
its argument/property/error semantics and behavior tests completed before a
standard capability can be advertised. “Absent” means not dispatched, not a
silently successful placeholder.

The [noncreate Email mutation boundary](email-mutation-preview.md) refines existing
update/destroy arguments, item/reference errors, null results and atomic outcomes.
Author checks, old vendor replay probe, independent focused engine acceptance and
actual no-send SDK/S3 pass. [Evidence](evidence-email-mutation-2026-12-19.json)
records the corrected diagnostic, preserving restart and separate seven-record
proof. Vendor draft creation and shared cleanup/submission helpers retain their
existing contracts. This is not standard MIME creation or full Mail.

The [Email/query boundary checkpoint](email-query-preview.md) refines the existing
query/resync methods without adding predicates or history. It intentionally makes
raw omitted/null limits both 1000 while the paired SDK retains explicit 50 for
typed omission; current cached values, ordering and query-v3 stay authoritative.
Author checks, independent engine review and actual no-send SDK/S3 pass.
[Evidence](evidence-email-query-2026-12-19.json) records the preserving development
restart and separate seven-record readback, with unchanged rows/history/bytes.
This is not body search, full Mail or external-client qualification.

The [Copy original-fraction correction](copy-contract.md#original-fraction-correction-checkpoint)
repairs fresh timestamp admission without changing the operation, two-phase
replay, Import/global Date or schema. Independent source review, affected scoped
checks and actual no-send SDK/S3 qualification pass; all existing rows and seven
provider records remain preserved. [Evidence](evidence-copy-date-precision-2026-12-19.json)
distinguishes scoped checks from the reused broad baseline. No standard Mail
completion is implied.

The [Email/import boundary preview](mail-import-preview.md) is a later bounded
delta: individually validatable items, private upload/source fences, shared
admission/work budgets, lossless selected dates and complete outcomes over the
existing writer. Independent engine review and actual no-send SDK/S3 qualification
pass, with all existing rows/migration records and seven provider proofs preserved.
[Evidence](evidence-mail-import-2026-12-19.json) records the exact scope; other
source origins, quotas, import replay and full Mail stay separate.

The [changes boundary preview](mail-changes-preview.md) refines the existing
Mailbox/Email/Thread journal reader: strict arguments, current Read before cursor
validation, producer-compatible canonical checkpoints and bounded atomic pages,
including empty continuing net deltas. Writers/SSE and schema remain unchanged.
Author checks, independent engine review and actual SDK/S3 qualification pass
with [separate evidence attribution](evidence-mail-changes-2026-12-19.json).
The preserving restart and seven-provider-record proof also pass with zero
sends; Identity/Submission changes and retention guarantees remain separate.

The [Mailbox/query completion preview](mailbox-query-preview.md) is a later
bounded read delta: five standard conditions/Boolean grammar, name/sortOrder,
independent tree behavior, strict arguments/windows and explicit queryChanges
resync over existing folders. sortOrder/subscription remain honest constant read
projections; writes, parent creation-filter references, query history and standard
capability/client qualification remain open. Author checks, assigned independent
review, preserving development restart and actual SDK/S3 qualification pass with
[separate source/evidence attribution](evidence-mailbox-query-2026-12-19.json).
The historical baseline below is not an assertion that these later reads remain
incomplete; broader standard Mail and external-client gates remain open.

| RFC surface | Baseline behavior | Remaining work |
| --- | --- | --- |
|8620 §2 Session/discovery | Delegated discovery, accounts, current grants, URLs, limits | Standard capability/account limits and complete core semantics audit |
|8620 §3 binary transfer | Bounded uploads, original-message downloads | Part blobs, complete headers/ranges/content negotiation, streaming/capacity qualification |
|8620 §3 request/response | Ordered calls, error tuples, Core/echo | Result references, createdIds and cross-call creation references, exact standard error/limit behavior |
|8620 §4 push | Bounded SSE Email/Mailbox hints, reconnect snapshot, revocation | Thread/Identity/Submission hints, standard event behavior audit; PushSubscription objects absent |
|8620 §5 /get | Mailbox/Email/Identity/Submission subsets | Standard defaults/null ids, complete projection/argument validation |
|8620 §5 /changes | Durable Mailbox/Email changes | Thread/Identity/Submission changes; complete boundary/error audit |
|8620 §5 /set | Mailbox and Email subsets, internal submission | Standard create/reference/patch/partial error semantics and missing writable properties |
|8620 §5 /copy | Absent | Cross-account authorization, blob preservation, IDs and atomic result semantics |
|8620 §5 /query | Mailbox/Email narrow filters/sorts/offsets | Anchors/negative positions, filter trees, comparators and text search |
|8620 §5 /queryChanges | Absent; canCalculateChanges=false | Correct query snapshots/diffs or explicit allowed cannotCalculateChanges behavior |
|8621 §1 capabilities | Preview only | Mandatory methods/properties/limits proven before standard Mail; submission and vacation separate |
|8621 §2 Mailbox | get/query/changes/set, hierarchy/counts/rights | Subscription writes, remaining filters/sorts/set options, role/default/error audit |
|8621 §3 Thread | Singleton IDs; creation/deletion records stored | Reference grouping, get/changes, collapse and stable late-arrival policy |
|8621 §4.1 Email | Core metadata, parsed headers, flat parts, bounded bodyValues | bodyStructure/part blobIds/cid/language/location; complete header forms and parsed-default semantics |
|8621 §4.2–4.3 Email/get/changes | Required explicit ids, selected properties, UTF-8 truncation, durable changes | Standard defaults/arguments/projections and error semantics audit |
|8621 §4.4–4.5 Email/query/queryChanges | inMailbox/hasKeyword/notKeyword, receivedAt | Collapse/anchors/filter trees/text/header/address/date/size/thread filters and comparators |
|8621 §4.6 Email/set | Keywords/mailbox patches, destroy, custom immutable plain-text draft creation/replacement | Standard MIME creation, HTML/inline parts/headers and comprehensive validation/item errors |
|8621 §4.7 Email/copy | Absent | Implement shared kernel with per-account grants and exact bytes |
|8621 §4.8 Email/import | Exact immutable bytes, per-principal upload ownership, guarded batch | RFC argument/result/reference/error audit and explicit duplicate import behavior |
|8621 §4.9 Email/parse | Absent | Authorized upload/raw blob parsing without import |
|8621 §5 SearchSnippet/get | Absent | Safe search snippets after actual text search |
|8621 §6 Identity | Current authorized send-as Identity/get | Standard identity fields/changes/set ownership and policy |
|8621 §7 EmailSubmission | Custom durable internal set/get, current grants, dedup/recovery | changes/query/queryChanges/cancellation/destruction/standard errors, Internet transport and actual provider status |
|8621 §8 VacationResponse | Absent | Separate capability; not a blocker to claiming Mail alone |

## Implementation order

1. Reference-based threading, reply preparation/headers, durable Thread state and
   collapsed queries; test imports/drafts/internal delivery through one kernel.
2. Core references/creation IDs and standard request/error contracts; complete read,
   query, MIME/attachment and ordinary Mail mutation operations with matching SDK.
3. Standard submission/identity behavior and durable transport transitions; preserve
   uncertain-reply replay and current-grant checks.
4. Isolated SES sending/receiving and S3 provider/storage journeys, after agreeing
   explicit development resource ownership. Provider acceptance is not delivery.

The first step does not imply completion of later rows. No production rollout or
native PostgreSQL protocol parity is implied. Track the current implementation
in [rollout status](rollout-status.md) and [thread/reply contract](thread-reply-contract.md).

## First milestone delta

The thread/reply milestone implements reference+subject namespaces, ancestor
reservations, Thread/get/changes, collapsed queries, Thread SSE, prepared reply
recipients/chains and structured reply draft headers. Migration preserves old
singleton rows rather than regrouping published IDs. Ordinary draft replacements
retain MIME Message-ID and group; changed normalized subjects fork. The baseline
rows above remain an inventory of eeffa62, not claims that those later changes
are absent. The remaining Core/Mail/Submission rows still gate standard capability
advertisement.

The subsequent [result-reference milestone](result-reference-contract.md) implements
ordered previous-result substitution with pointer/wildcard behavior and bounded
expansions. Creation-ID maps and same-call dependency ordering were separate at
that checkpoint; the next slice below records their narrower implemented subset.

The later [creation-reference slice](creation-reference-contract.md) accepts and
returns global creation maps, resolves known record ID fields and orders Mailbox
parent dependencies. Complete standard per-item errors and general MIME creation
remain unfinished, so this still does not open the standard capability gate.

The [expanded-query checkpoint](query-contract.md) adds bounded boolean predicates,
thread-wide flags, complete parsed-header substring conditions, date/size/attachment
filters, anchors/signed offsets and supported multi-comparators. QueryChanges is
dispatched with an explicit cannotCalculateChanges/full-resync response. It is not
a body-search index or a query-history implementation. Full RFC completion is now
decoupled from the selected SES/S3 vertical slice; the remaining matrix stays open.

## MIME preview delta

The [MIME preview](mime-parts-contract.md) implements bodyStructure/bodyProperties,
scoped part blob IDs, decoded leaf downloads, charset/encoding flags and LF body
values while preserving exact downloaded octets. All existing Emails derive the
view from canonical bytes on demand; metadata-only summaries remain PG reads.
This closes the selected structure/part gap, not all header forms, RFC body
decomposition, MIME creation, streaming or standard Mail capability gates.
Independent review and actual SDK/S3/browser qualification are recorded with
[exact revisions and evidence attribution](evidence-mime-2026-12-19.json); these do
not qualify native PostgreSQL protocol adapters or production hosting.

External JMAP clients remain unqualified: hosted HTTP currently accepts the
server-delegated assertion contract. External-client app-credential authentication,
its JMAP scope/discovery/session lifecycle and actual client interoperability must
be designed and tested separately; SDK/browser evidence does not cover them.

The [cross-account copy preview](copy-contract.md) adds metadata-only logical
copies with separate guarded source cleanup and optional durable UUID replay.
Author checks, independent engine review and actual SDK/S3 qualification pass.
Other standard methods/defaults/header forms and capability gates remain open.

The [Email/parse preview](email-parse-contract.md) interprets authorized raw,
private-upload and nested-part bytes without importing Email/thread state. Versioned
derived IDs retain origin privacy, expiry and current grants; canonical p_ paths
and bytes remain stable. Hosted large encoded-message ingestion/download now agree.
Author checks, independent review and actual SDK/S3 qualification pass.
The baseline table above is historical, not an assertion that these later methods
remain absent. Standard Mail and external-client credential qualification stay open.

The [canonical header projections](header-projections-contract.md) add explicit
Raw, Text, Addresses, GroupedAddresses, MessageIds, Date and URLs selectors shared
by Get, Parse and MIME bodyProperties. Header-only Get can recover headers without
decoding a malformed body; Parse and full MIME reads retain strict validation.
Author checks, independent engine review and actual SDK/S3 qualification pass.
The existing provider jobs/hashes/thread survive a no-send final readback.
That explicit-selector checkpoint left cached convenience fields unchanged. The
subsequent cache milestone below records their separately versioned repair.

## Canonical convenience-cache preview

The [agreed cache contract](canonical-header-cache-contract-draft.md) versions the
eleven convenience fields separately from frozen grouping/draft facts. New raw
mail uses canonical2; unreconstructed legacy0/1 reads remain honest, and only the
explicit bounded operator repairs selected rows. The additive migration performs
no startup rewrite. Canonical UTC Date tuples reconcile query order, with Email
updates only for observable fields or effective sort changes. Optional local
parent reply context preserves current-authorized canonical-parent preference;
existing thread IDs/keys, raw bytes and accepted replay results remain immutable.

[Author and independent checks plus phased SDK/S3 evidence](evidence-canonical-header-cache-2026-12-19.json)
pass for the selected development scopes, including seven prior provider proofs
with zero sends. This is not general account reconciliation. Remote canonical/v1
subject namespace differences remain possible for both historical and future raw
inputs. The following Get checkpoint completes its separately selected read
boundary; full-body/search/MIME creation, external-client authentication and
remaining standard capability gates stay open.

## Existing Get boundary checkpoint

The [bounded Get implementation](get-preview.md) follows the separately frozen
five-method argument/default/ID-partition contract. Email/Thread gain bounded all
reads; complete unique outcomes and finite count errors are consistent with the
explicit Identity total-cap and MIME preview exceptions. Existing projections,
cache formats, states, source bytes and grants remain authoritative. Author checks
cover the read boundaries and blocked all-read state/current-source cases;
independent review and matching actual SDK/S3 qualification pass. The
[revisioned evidence](evidence-get-2026-12-19.json) retains the numeric correction,
explicit precision limitation and seven-provider-proof no-send preservation.
This closes the selected read-envelope gap only, not standard Mail/submission,
unbounded body semantics or external/native client qualification.
