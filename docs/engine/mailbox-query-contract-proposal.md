# Mailbox query completion: agreed bounded contract

Joint engine/SDK agreement frozen before implementation. Base main is
`2331999eebbe5da5f8ab0c7c85d4ccf4fd13bff5`, after the qualified Get pair.
This contract commit changes no runtime, schema, data, configuration or capability.
Record its exact commit and acceptance scope in issue5 before implementation.
The historical proposal filename preserves links. No existing service upgrade or
fixture mutation is selected by this document; those wait for independently
reviewed implementation and the coordinated preserving handoff.

## Existing path and selected delta

`hosted/jmap.rs` already dispatches Mailbox/query and Mailbox/queryChanges.
The shared `hosted/query.rs` currently permits only an empty Mailbox filter and
one name comparator. It accepts Email-only collapseThreads=false/null, defaults
an omitted limit to50 but null to1000, and labels candidate overflow
unsupportedFilter. queryChanges checks access and a bounded state string, ignores
other arguments, and returns cannotCalculateChanges.

Complete this Mailbox read boundary over the existing folders and grants. Separate
Mailbox argument validation/evaluation from the existing Email path rather than
silently changing Email/query or Email/queryChanges. Reuse current result
references, safe method errors and Unicode folding. No new dispatch method,
folder store, subscription/order writer, schema, index, query history, background
work, raw object access, retry or UI is selected.

The reference model is [RFC8620 sections5.5/5.6](https://www.rfc-editor.org/rfc/rfc8620.html#section-5.5)
and [RFC8621 sections2.3/2.4](https://www.rfc-editor.org/rfc/rfc8621.html#section-2.3).
The explicit capacity and compatibility policies below remain preview limits;
this milestone does not qualify standard Mail or external-client authentication.

## Mailbox/query arguments

Only these exact argument keys are accepted after existing result-reference
resolution: accountId,filter,sort,position,anchor,anchorOffset,limit,calculateTotal,
sortAsTree,filterAsTree. Unknown keys, including collapseThreads even false/null,
yield invalidArguments. The outer Request envelope is a separate boundary.

| Argument | Agreed raw engine policy |
| --- | --- |
| accountId | Required protocol Id. Reuse1..255 ASCII alphanumeric/underscore/hyphen grammar. Only an exact native lowercase hyphenated UUID resolves; other valid tokens/aliases return accountNotFound, malformed type/syntax/null invalidArguments. |
| filter | Omission/null means all; otherwise a condition/operator object below. |
| sort | Omission/null/[] selects stable name ascending, UUID ascending ties. Otherwise at most4 comparators below. |
| position | Non-null Int, default0. |
| anchor | Id or null, defaultnull; valid foreign/unknown/non-native tokens never alias/look up another account. |
| anchorOffset | Non-null Int, default0; type-validated even without an anchor. |
| limit | UnsignedInt or null, defaultnull. Null/omission clamps to1000; positive values clamp to1000; zero returns no IDs. |
| calculateTotal | Non-null Boolean, defaultfalse. |
| sortAsTree,filterAsTree | Separate non-null Booleans, each defaultfalse. |

For these selected Mailbox numeric fields only, use the already-agreed parsed
JSON Number policy: preserve exact integer-token decoding; accept represented
finite integral decimal/exponent values in the safe integer range
[-9007199254740991,9007199254740991], with nonnegative values for UnsignedInt.
Negative zero is0; fractions, overflow, strings, booleans and disallowed nulls
reject. Existing parser precision remains a preview limitation, not lexical
number reconstruction. No global decoder/dependency/Email/Parse/digest expansion.
Reuse one owning primitive rather than divergent numeric rules.

This deliberately makes Mailbox's nullable limit omission/null equivalent and
changes only its former omitted50 default. The typed page helper sends50
explicitly; existing Email/query retains its established behavior.

## Filter conditions and operators

The five supported condition keys are parentId,name,role,hasAnyRole,isSubscribed.
Keys combine with AND; {} matches all. Presence is retained for the nullable
parentId and role fields, so omission and explicitnull are different predicates.

- parentId: valid Id or null. Match the stored parent exactly; null matches roots.
  A valid non-native/foreign/deleted token matches none without a foreign lookup.
- name: non-null String, at most1024 UTF-8 bytes, no NUL. Literal contains after
  applying the existing `dav_query::fold(...,"i;unicode-casemap")` to both sides.
  Empty string matches all names; percent, underscore and SQL-looking input have
  no pattern/query meaning. Do not add another case/normalization implementation.
- role: non-null String or explicitnull. Case-sensitive exact equality, at most
  255 UTF-8 bytes, no NUL; empty/unknown role strings simply match none.
- hasAnyRole: non-null Boolean, compares whether role is non-null.
- isSubscribed: non-null Boolean, compares the current Mailbox/get projection.
  That projection is always true; false therefore matches no Mailboxes. No new
  per-user subscription semantics are invented.

Existing creation-ID traversal does not resolve Mailbox/query parentId filters.
Retain that explicit preview gap in this slice: a literal #creationId is invalid
Id syntax here, even after an earlier Mailbox/set in the same request. Do not
expand generic traversal or substitute names/roles. An existing whole-result
reference resolving to a concrete filter/parent ID remains usable; raw standard
creation-reference completion is a separate inventory item.

Operators have exactly operator and conditions, with operator AND/OR/NOT and an
array of child filters. AND requires all children; OR any; NOT none. Empty AND/NOT
matches all, empty OR none. Root depth is1, at most8 levels; a shared budget of64
counts every operator/condition object plus each condition property. There is no
per-branch reset. Unknown condition names return unsupportedFilter; malformed
known values, operators, extra operator keys and excessive complexity return
invalidArguments. No scalar/array masquerades as a condition.

## Sorting and the existing folder forest

Each comparator has only property,isAscending,collation. property is a non-null
String; isAscending is non-null Boolean defaulttrue; collation, when supplied,
is a non-null String. Unknown comparator members (including Email keyword even
null) or malformed shapes yield invalidArguments. A syntactically valid unknown
property yields unsupportedSort.

- name uses the existing Unicode casemap; omitted collation selects that same
  comparator. Only i;unicode-casemap is supported for strings; other names return
  unsupportedSort.
- sortOrder compares the current Mailbox/get constant0. A well-typed collation
  string is ignored for this numeric property. No persistent order is added.

Comparators apply in order, at most4; remaining ties always use UUID ascending,
independent of comparator directions. Duplicate comparators are permitted.

With sortAsTree, build the complete same-account forest, sort each sibling set
with those comparators, and produce iterative preorder. This gives ancestors
precedence even for descending sorts, and orders separate branches by their
nearest sibling ancestors. Compute ordering before dropping filtered nodes: a
matching descendant of an excluded parent keeps that branch's correct rank.

With filterAsTree, a node passes only if its own filter and every ancestor's
filter pass. Compute the ancestor-pass bit once during traversal; never repeat
ancestor walks for each candidate. The two flags are independent: tree filtering
can accompany flat sorting. If both are false, no ancestry traversal is needed.

Either tree flag requires a valid forest for all selected account candidates.
A missing/cross-account parent or cycle is a stored-data failure: serverFail,
no partial results and no lookup/repair outside the selected account. Detect
cycles/unvisited nodes iteratively. There is no extra shallow depth cutoff or
recursive call stack: at most10000 candidate nodes/9999 edges per path. Existing
Mailbox/set hierarchy validation is unchanged.

## Work, access, state and result window

Authorize current Read using the same application/tenant/principal/account
transaction and locks as existing mail reads. Capture Mailbox object state and
all fixed candidate metadata under those locks; retain them through computation
and transaction completion. Current removal/revocation must not gain a weaker
path through query or result-reference Get. No metadata mirror or object I/O.

Capacity is over the entire authorized account, BEFORE filtering, not only the
matching set. Select at most10001 candidates; more than10000 fails with finite
preview tooManyObjects. Never truncate candidates or relabel that failure as an
unsupported filter. No candidate count, hierarchy or content from other accounts
is exposed. This is a conservative bounded implementation, not a scale claim.

Before transferring variable name/role payloads, SQL must enforce a cumulative
8MiB UTF-8 source-text cap over the bounded candidates. The cap and permitted
payload must share ONE SQL snapshot/conditional transfer, or equivalent owned
row locks. A cap query followed by an unguarded payload SELECT is insufficient:
direct legacy SQL can enlarge a field between statements. Test concurrent growth.

All variable candidate/filter/sort text, roles and retained clones are charged
to one64MiB logical work budget; no per-node/term reset or uncharged payload
cloning. Charge Unicode expansion WHILE producing the folded output, before
appending each encoded character. Do not allocate an entire expanded String and
charge it afterward. Factor/reuse the existing titlecase+NFKD iterator semantics
through a bounded collector, preserving existing fold outputs/callers rather
than duplicating a normalizer. Test combining/expansion cases and primitive parity.
Exceeding either byte cap yields tooLarge, without partial IDs. These bounds
include legacy/direct-SQL oversized text; a candidate count alone must not permit
unbounded transfer. UUID/parent links and small fixed
fields are separately bounded by the candidate cap. Iterative evaluation performs
at most64 predicate terms per node, visits each forest node/edge once, and uses
bounded sibling/flat comparison sorting. No uncancellable object/CPU job or new
object-port abstraction is introduced.

Filter, sort and optional tree rules determine the complete ordered IDs first;
then apply anchor/window. An anchor is looked up only in those final IDs; a
filtered, missing, deleted, foreign or non-native anchor returns anchorNotFound.
It overrides position. Add anchorOffset using checked wide arithmetic, clamp
negative results to0. Without anchor, ignore the validated anchorOffset; negative
position adds the final result count and clamps to0. A position at/after the end
returns ids[].

Explicit preview arithmetic edge: if anchor index plus a valid positive
offset exceeds the maximum protocol safe integer, return invalidArguments rather
than emit an out-of-range UnsignedInt or silently wrap/saturate. This affects only
unrepresentable combined positions; ordinary large valid positions still return
an empty list. This preview edge is accepted by both owning roles.

Response: accountId,queryState,canCalculateChanges:false,position,ids; total is
present only when calculateTotal=true. IDs are unique canonical account-bound
UUIDs, in final order, at most1000. Return limit only when the server supplied or
clamped it (null/omission or requested>1000); omit it when honoring an explicit
0..1000 limit. The lower-level SDK must accept this RFC optional field.

Use policy `query-v3-Mailbox` with the existing Mailbox state counter. Same query
arguments and unchanged relevant data give a stable token; coarse false-positive
invalidation is allowed. Policy upgrade changes queryState without changing any
Mailbox/Email/Thread object or /changes state. Rename/reparent/create/delete
invalidate via existing Mailbox changes. No query-argument hashing/history table
or cross-call snapshot promise is added; Email query-v3 remains untouched.

## Mailbox/queryChanges means explicit full resync

Accept only accountId,filter,sort,sinceQueryState,maxChanges,upToId,calculateTotal.
Filter/sort use the same validated grammar above. sinceQueryState is required
String, at most2048 UTF-8 bytes (including an empty unknown token); maxChanges is
UnsignedInt|null defaultnull; upToId Id|null defaultnull; calculateTotal non-null
Boolean defaultfalse. The same selected represented-number rule applies to
maxChanges. Reject unknown keys, including tree/window/Email-only flags, even
false/null. RFC8621 adds no tree arguments to this method.

Validate structure/types/filter/sort and current account Read, then always return
cannotCalculateChanges. Do not return invented empty diffs, count-limit errors,
query history, total, old/new states or added/removed lists. An unknown state
still means resync; invalid argument syntax and revoked account access are not
hidden by a generic resync response. Email/queryChanges keeps its existing path.

## Discovery and SDK agreement

After tested implementation, add preview.features.mailboxQuery=true. Numeric
preview limits (outside Boolean features) are maxMailboxQueryCandidates=10000,
maxMailboxQueryLimit=1000,maxMailboxQuerySourceBytes=8388608,
maxMailboxQueryWorkBytes=67108864. Existing capability-sensitive Session state
must change. No standard Mail capability is advertised by this work.

SDK follows the same kernel in existing mailboxes.ts. Reuse the current Mailbox
DTO with unchanged type/shape and existing canonical lowercase UUID typed subset;
do not normalize raw aliases. Add queryMailboxes and getMailboxListPage, avoiding
the existing Email conversation getMailboxPage name. Preview-only query requires
the tested mailboxQuery flag; preview page additionally requires existing
resultReferences. A future standard Mail/Core path can rely on those standards.

The lower-level query helper supports the tested query grammar and up to1000
returned IDs. The page helper sends explicit limit0..100, default50; null is not
part of this typed subset. One existing result-reference batch performs
Mailbox/query then Mailbox/get using the query IDs. Validate response account,
unique query IDs and complete/disjoint Get list/notFound against those selected
IDs. Return {query,mailboxes} with both states and missing selections retained.
No automatic pagination/splitting/retry or atomic snapshot claim. Concurrent
deletion between methods may be notFound; concurrent revocation must deny Get.
Raw call retains queryChanges/cannotCalculateChanges; no always-failing helper.

## Acceptance and non-goals

Use disposable tenants/databases for all mutation fixtures. Cover:

- Strict unknown/null/type arguments and numeric1/1.0/1e0, negative zero, safe
  limits, fractions/overflow; Email query behavior unchanged.
- Five conditions, nullable presence, AND/OR/NOT truth tables/depth/shared budget,
  Unicode/literal contains, unknown/foreign parent and contradictory role terms.
- name/sortOrder, mixed/duplicate comparators, UUID ties, collation typing and
  unsupported errors; honest constant subscription/order values.
- Forest ordering across excluded ancestors, both tree flags independently,
  ascending/descending sibling order, deep chain, corrupt cycle/orphan privacy.
- Anchor after filter/tree/sort, offsets/negative positions, empty/zero/omitted/
  null/clamped windows and optional total/limit, checked arithmetic edge.
- 101-folder query→Get pages,1000-page clamp,10000/10001 candidate capacity,
  concurrent legacy text enlargement, budgeted Unicode expansion/parity and
  oversized text/work guards with no partial output.
- Query-state stability/change policy, no read-induced writes, current Read-only
  access/removal/rejoin, ordered result-reference deletion/revocation handling,
  raw Email bytes/object states unchanged and explicit queryChanges resync.

Run author Rust/fmt/Clippy, real PostgreSQL HTTP and verified TLS, independent
exact-head engine/SDK review, preserving owned21995-only coordinated upgrade and
actual SDK/S3 no-send qualification. Preserve all existing rows/migrations and
seven accepted provider records, raw hashes and threads. No live upgrade, apply,
grant change, send, frontend restart or infrastructure mutation during design.
External-client authentication, body/search/MIME creation, standard capability
readiness and remaining Mailbox writes stay separate inventory items.
