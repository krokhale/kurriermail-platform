# Mail changes: agreed bounded read contract

Joint engine/SDK agreement frozen before implementation. Base main is
`abc47ed17f09e73dd22c2d13d9005ea2140caca3`, after the merged Mailbox query pair.
Record this exact revision and selected scope in issue5 before runtime edits.
The historical proposal filename preserves links. This commit changes no runtime,
schema or data; the current qualified development service remains unchanged.

## Existing implementation and selected scope

Mailbox/changes, Email/changes and Thread/changes already dispatch through
Kernel.mail_changes and the same engine_changes journal. The reader captures a
per-account/type high-water mark under current Read locks, fetches at most10001
fixed rows and groups complete atomic checkpoints. It coalesces each object's
first/last lifecycle, emits deterministic UUID order and always returns
Mailbox.updatedProperties=null. It adds no journal record itself.

Current boundary gaps: serde UUID aliases resolve; maxChanges uses token-only
usize decoding and rejects values above1000; sinceState is unbounded and decoded
before current Read; the shared decoder accepts alternate numeric spellings in
the decoded payload. SDK helpers check shape/account only and discard Mailbox's
extra metadata. Correct these selected read boundaries without changing writers.

Reuse the existing journal, Get/set/SSE state format, grants and safe errors.
No schema/index, pruning/retention job, new history, SSE behavior, object I/O,
Identity/Submission change method, cache repair, retry, UI or external-client
authentication is selected. Reject unsupported internal kind strings explicitly;
the three HTTP dispatch names remain the same.

Reference: [RFC8620 section5.2](https://www.rfc-editor.org/rfc/rfc8620.html#section-5.2),
[Mailbox/changes](https://www.rfc-editor.org/rfc/rfc8621.html#section-2.2),
[Thread/changes](https://www.rfc-editor.org/rfc/rfc8621.html#section-3.2) and
[Email/changes](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.3).
The standard allows lifecycle overlap across the three arrays. The engine's
current stronger coalescing is its deterministic output policy, not a universal
RFC restriction imposed on SDK responses.

## Request boundary and error precedence

Only accountId,sinceState,maxChanges are accepted after existing result-reference
resolution. Unknown members, even null/false, return invalidArguments. This does
not change the outer Request envelope's separate compatibility policy.

- accountId is a required protocol Id:1..255 ASCII alphanumeric/underscore/hyphen.
  Only an exact native lowercase hyphenated UUID resolves. Other valid tokens or
  aliases return accountNotFound; malformed type/syntax/null is invalidArguments.
  This matches the selected Get/Mailbox query identity boundary, with no alias
  normalization or foreign lookup.
- sinceState is required non-null String, at most2048 UTF-8 bytes. Missing,
  wrong type/null or excess length is invalidArguments. Empty strings and other
  syntactically bounded strings reach semantic cursor validation below; they do
  not imply an initial state or invented empty delta.
- maxChanges is UnsignedInt|null. Omission/null selects the server's1000-ID page
  bound. An explicit non-null value must be positive; zero, negative, fractional,
  overflow, boolean, string and other malformed values return invalidArguments.
  Accept1..9007199254740991 through the existing represented-Number primitive,
  preserving exact integer tokens and accepting represented integral decimal/
  exponent forms. Negative zero is zero and therefore invalid here. Existing
  parser precision is retained; no lexical recovery/global decoder change.
  The server may return fewer: effective page maximum=min(requested,1000).
  Values above1000 no longer fail merely for exceeding that internal bound.

Validate shape/types/syntax/length first. For native accounts, authorize current
Read (application,tenant,principal,account/member active relationships) BEFORE
semantic cursor decoding, comparison or history lookup. A removed/revoked account
must not get a cursor-dependent cannotCalculateChanges response ahead of the
normal safe account-access error. Earlier actor-resolution failures retain their
existing behavior. No permission is restored or inferred from a state string.

## Cursor validity and compatibility

Keep the emitted URL-safe unpadded v1 account/type/nonnegative-i64 checkpoint
format and every honestly issued existing Get/set/changes/SSE token. In this
reader only, reuse the current decode primitive then require exact canonical
re-encoding to the input token. This rejects alternate number spellings, UUID
spellings or noncanonical encodings instead of aliasing them. Do not tighten the
shared decoder used by write guards/replay, change request digests or rewrite
already accepted results.

Under the same current-access transaction, capture the selected type's current
maximum journal checkpoint. A decoded cursor must be zero or an existing positive
checkpoint in this account/type journal and must not exceed that maximum. Use the
existing account/type/state index; no issued-token table is added. Existing emitted
states use zero or actual type checkpoints; gaps in the global account counter
caused by another type are not new valid synthetic cursors. Prove this compatibility
against actual Get/set/import/copy/context/SSE outputs in acceptance tests.

Bounded malformed/unsupported versions, wrong account/type/query state, missing
positive checkpoints, future checkpoints, malformed base64/UTF-8/numbers and an
empty token all return cannotCalculateChanges AFTER current Read. No raw decoder,
history or database diagnostics enter the method error. Zero means the existing
initial checkpoint, not a promise to enumerate initial default objects or a new
bootstrap API; callers obtain authoritative states from normal reads.

No state-format version bump or state/data migration is needed. This slice does
not offer a30-day changes-retention guarantee; the bounded interval guard below
can require explicit full resynchronization even while journal rows are retained.

### Producer audit at the reconciled base

This is a source audit, not a claim that new runtime acceptance tests have run.
Every selected successful producer uses mail::state and a per-kind journal
maximum, zero, or a consumed checkpoint. No positive type cursor is taken from
the global account counter without a corresponding selected-type journal row.

| Producer | Origin of its emitted checkpoint |
| --- | --- |
| Mailbox/Email Get in mail.rs | current(account,kind); Email all-read captures that same Email maximum as initial_state before object work |
| Email header/MIME Get in header_get.rs | The captured initial_state or current Email maximum; later source deletion retains the conservative cursor and does not remove its journal row |
| Thread Get in threads.rs | current(account,Thread), including zero for no type records |
| Email/Mailbox set in mutations.rs | Corresponding type current before and after the owning transaction |
| Draft save/replacement/rejection in compose.rs | Email current before/after, including invalid-context result; replay returns the original stored canonical result unchanged |
| Email import in mail.rs | Email current before/after the guarded import transaction |
| Email copy in copy.rs | Target Email current for copy; source Email current for successful implicit cleanup; failed cleanup is an error outcome, not a fabricated successful cursor |
| Submission's implicit Email/set in submission.rs | Email current before/after its actual Email patch; the primary Submission cursor is a different kind and outside this slice |
| SSE state payload in events.rs | max(engine_changes.state) grouped by account/type or zero, passed to the same state encoder |
| Existing changes pages in mail.rs | Last consumed type checkpoint, or captured type current; oldState echoes the request |

The shared encoder emits canonical decimal i64 and canonical account UUID in
unpadded URL-safe base64. Query states use separate query-kind prefixes; Session
state, event IDs, DAV and Identity/Submission state are not selected object
cursors. The source/migration audit finds no production journal DELETE, UPDATE
or TRUNCATE path; owning lifecycle deletion leaves historical change rows.
The compatibility tests below must exercise these actual producers, including
conservative Get and replayed results, without modifying their codecs/writers.

## Atomic page selection and lifecycle reduction

Read only fixed checkpoint/UUID/finite change-kind columns in ascending checkpoint,
then UUID order, from since<state<=capturedCurrent. More than10000 raw rows in
that interval returns cannotCalculateChanges with NO partial successful page.
The existing10001 sentinel detection remains a bounded preview policy; this is
not a newly introduced history or scale claim. Response arrays are bounded by
the effective maximum of1000 IDs, and no parsed mail, body/header JSON or blob is
loaded. Counts, cursors and arrays do not grant access to later object reads.

Consume complete ascending atomic checkpoints, never split a checkpoint just to
fill a page. Conservatively count DISTINCT TOUCHED object IDs in the selected
prefix against the effective page maximum. This can include an ID later cancelled
within that prefix, so the server can return fewer net IDs than the caller limit.
If the first complete checkpoint cannot fit, return cannotCalculateChanges.
Otherwise stop before the next checkpoint that would exceed the bound. Keep one
bounded reduction map; do not repeatedly clone full ID/text sets to test cardinality.

For each object in the selected prefix, apply the existing deterministic policy:

- First created, last created/updated: created only.
- First created, last destroyed: omit from every array (net cancellation).
- First updated, last destroyed: destroyed only.
- Other existing live objects touched: updated only; an existing object ending
  destroyed appears only in destroyed.

The owning writers preserve logical-ID non-reuse and actual lifecycle order;
this reader neither resurrects objects nor changes published IDs. Engine arrays
are unique within each list, disjoint across lists, and UUID ascending. That is
the chosen native engine policy; the SDK rules below intentionally accept the
RFC-permitted cross-array overlap from a conforming response.

Return accountId,oldState,newState,hasMoreChanges,created,updated,destroyed.
oldState echoes the exact caller token. newState is the last fully consumed
checkpoint (or captured current if no changes). hasMoreChanges compares this
boundary to the captured current maximum, not to whether net arrays are empty.
When false, newState is the captured current state. New mutations after the call
remain recoverable from that cursor; this is not a multi-call snapshot promise.

An empty net delta MAY advance newState, and MAY have hasMoreChanges=true after
create/destroy cancellation consumes page capacity. Returning hasMoreChanges=true
or a nonempty delta without advancing the token is invalid. A no-change call may
return oldState==newState with all arrays empty and hasMoreChanges=false. A client
must never infer completion from empty arrays or assume every advancing cursor
contains a visible object delta.

Mailbox alone includes updatedProperties:String[]|null. The existing journal
cannot prove count-only property changes, so the engine keeps null, including
empty pages; it does not invent a property-level journal. Email/Thread responses
do not acquire that field. Current Read locks, captured high-water mark and fixed
journal selection stay in the same transaction through response computation.

## Discovery, SDK DTOs and validation

Retain the existing durableChanges feature and method advertisement; no new
Boolean is needed for the same journal methods. Add numeric preview limits
maxChangesIds=1000 and maxChangesJournalRows=10000 outside features, updating
capability-sensitive Session state only. Object state/SSE policy is unchanged.
No standard Mail capability follows from this work.

The SDK owner uses a concrete changes.ts for shared delta schemas/guard and the
three-method factory, composed inside the existing createMailClient. Remove the
old schema/helper/wrappers rather than retaining a parallel implementation.
Reexport existing MailChanges and add the specific MailboxChanges type; preserve
the direct factory/public method surface. Reuse the same Call, method caller and
finite errors, with no extra transport or runtime registry.

The SDK owner keeps existing helper signatures. Typed accounts and delta IDs use
the established canonical lowercase UUID subset; states remain opaque bounded
UTF-8 strings and are never parsed/rebuilt into counters by the SDK. Optional
maxChanges retains its explicit1..1000 numeric subset; when omitted, send1000
explicitly to establish a known response bound. Raw call retains nullable/larger
raw-engine values. No automatic loop, retry, split, inferred resync or write.

Successful typed changes responses must:

- Match accountId exactly and echo oldState exactly to the input token.
- Carry bounded opaque old/new state strings, a Boolean hasMoreChanges and three
  arrays of canonical UUIDs. Agreed native typed policy: reject duplicates
  WITHIN one list, without deduplication/repair. This is an explicit typed engine
  contract, not a claim that RFC5.2 has a general uniqueness sentence.
- Preserve allowed overlaps ACROSS the three lists and each list's returned
  order. Count all RETURNED ENTRIES across arrays, including overlaps, against
  the actual explicit requested bound. Never impose cross-list disjointness or
  silently coalesce a successful server response in the client.
- Require newState!=oldState if hasMoreChanges is true OR any delta entry exists.
  Accept an advancing empty delta with either Boolean, and a stable empty final
  response. Do not derive total/order/current liveness from the delta IDs.

Return a Mailbox-specific DTO preserving updatedProperties. It accepts null or a
unique array of the four count properties totalEmails,unreadEmails,totalThreads,
unreadThreads (including an empty array); require the field for Mailbox.
Email/Thread retain their ordinary changes DTO without a fabricated optional
Mailbox field. Raw call still exposes unmodeled extension fields.

Existing method capability/advertisement checks are sufficient; add no new SDK
feature gate. The server retains durableChanges and publishes the numeric limits;
a future standard Mail path uses the existing capability resolver. Method/call-ID
handling and finite errors are reused. cannotCalculateChanges stays a visible resync outcome,
not an empty success or automatic re-request. The engine remains the authority
for lifecycle/account access; SDK binding does not authorize subsequent Get.

## Acceptance and handoff

Use only new disposable accounts/tenants/databases. Cover all three methods:

- Unknown/malformed/null/missing arguments, Id aliases, byte bounds, required
  positive maxChanges,1/1.0/1e0,negative zero,large safe values and represented
  fractions/overflow; no global Get/write/Email query semantic expansion.
- Valid old v1 Get/set/import/copy/SSE states, zero/future/wrong-type/foreign/query
  tokens, alternate spellings/missing checkpoint, current Read-before-cursor
  denial and Read-only/current removal/rejoin behavior.
- Complete checkpoint page cuts, too-wide first checkpoint, repeated updates,
  create-update/destroy combinations,10000/10001 raw intervals, stable no-change
  response and EMPTY advancing/continuing net pages with exact replay of reads.
- Concatenated pages reconcile to normal Get; later object deletion remains a
  normal authorized Get missing outcome, not an authority from a delta ID.
- Same-transaction high-water/current access, no journal/object state or canonical
  byte changes from reads, preserved raw/part bytes, no object-store calls.
- SDK exact account/oldState, malformed arrays/within-list duplicates, POSITIVE
  cross-list lifecycle overlaps/order/entry-budget, progress/stuck-token cases,
  Mailbox count metadata and no fabricated Email/Thread metadata; no retries.

Owning Rust/fmt/Clippy and disposable HTTP/verified-TLS/PG checks, independent
exact-source engine/SDK review, then a coordinated owned21995-only preserving
development handoff and actual SDK/S3 no-send qualification. Preserve all existing
rows/columns/nine migrations/configs and seven prior provider proofs. No startup
backfill, grant change, send, apply, frontend restart, infrastructure or production
deployment is selected. Final readiness follows evidence and exact-head review.
