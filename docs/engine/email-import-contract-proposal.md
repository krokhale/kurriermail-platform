# Email/import agreed bounded contract

Joint engine/SDK scope and the clarified date/SDK policies are agreed, based on
reconciled main
`86cafc7a93e4018b72ec8c374e8e3d9238058f2f` after the changes pair.
Record this exact frozen revision in issue5 before runtime edits. The historical
proposal filename preserves links. This contract commit changes no runtime,
schema, test or dependency source, service or existing data. Its standalone
[date-design evidence](evidence-import-date-design-2026-12-19.json) settles the
SQLx range and lexical-precision questions without qualifying Email/import itself.

References: [RFC8621 section4.8](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.8),
[RFC8620 errors](https://www.rfc-editor.org/rfc/rfc8620.html#section-3.6),
[creation references](https://www.rfc-editor.org/rfc/rfc8620.html#section-5.3)
and [Date/UTCDate](https://www.rfc-editor.org/rfc/rfc8620.html#section-1.4).
The RFC specifies individually atomic imports, property-specific item failures,
independent IDs when duplicates are allowed, a Received-header/import-time default
and a success/error partition keyed by creation ID. The policies below select
the bounded native preview and explicitly identify its remaining exceptions.

## Source inventory and selected scope

`hosted/mail.rs` owns ImportArgs, ImportEmail, prepare_import, import_prepared and
mail_import. It deserializes the complete map into typed items before account
authorization; one malformed item therefore aborts its valid neighbors. The
per-item struct silently ignores unknown properties. A valid map above100 is
invalidArguments. Native account/folder/upload UUID aliases resolve. Source and
folder absence becomes notFound, whereas invalid item properties need their own
failure. Creation resolution currently aborts the method on mailbox alias
collisions. The SDK's inline importMessages checks the account and value shape,
but does not bind a complete creation-key partition or distinct created IDs.

Preparation already happens outside the final account write lock. Private
unexpired upload metadata is loaded and canonical metadata prepared, followed by
a current Modify/state recheck and one batch commit. insert_email allocates
memberships/UIDs and writes Email/Thread/Mailbox changes; audit is in that same
transaction. Infrastructure or UID-capacity failure rolls back the batch. This
durability policy is retained. The current final upload lookup checks existence
but not the prepared hash/size association, and uses transaction-start now() for
expiry. Preparation repeats for identical source hashes and has no shared call
work/source budget. Its shared upload_metadata helper has only this import caller.
PreparedImport retains metadata/hash/size, not the entire raw source; Write::raw
already omits the four body-cache fields. The gap is cumulative preparation work
and its selected cap, not an allegation that all raw buffers are retained today.

The current explicit receivedAt decoder is chrono's RFC3339/ISO-compatible Utc
deserializer, accepting offsets and expanded-year extensions; SQLx persists
microseconds. Omission/null uses a separate server timestamp per item and ignores
Received. The existing copy operation already rejects leap/submicrosecond values
and has a stricter UTC lexical policy. These are distinct existing contracts.

Select only this existing method's arguments, isolated item errors, references,
preparation bounds/source fencing, default date and SDK outcome binding. Reuse the
same uploads, immutable object port, metadata format2/frozen operational facts,
thread assignment, current grants, UID allocator and journal. No schema/store,
new blob origin, Send-as/submission, replay token, automatic retry, backfill,
quota policy, UI, infrastructure or standard-Mail claim is selected.

## Method arguments and precedence

Only accountId, emails and ifInState are accepted after normal result-reference
resolution. Unknown method fields, missing/wrong/null required fields and bad
creation-ID syntax are invalidArguments. Keep the outer Request's separate
forward-compatibility policy unchanged.

- accountId: required protocol Id,1..255 ASCII alphanumeric/underscore/hyphen.
  Only exact lowercase hyphenated native UUIDs resolve; valid unknown/alias tokens
  return the normal accountNotFound. No silent alias normalization.
- emails: required object keyed by protocol creation IDs, including {}. Values
  are inspected independently; malformed item values are not method-shape errors.
  Validate all key syntax, then reject more than100 entries as requestTooLarge
  before item semantics, account lookup or object work. Existing HTTP/request
  byte limits still apply. Duplicate JSON keys remain the existing decoder's
  separate inventory gap; no global decoder/digest change is selected.
- ifInState: String|null, omission/null means no guard. A supplied string is at
  most2048 UTF-8 bytes; empty is a bounded but nonmatching state, not omission.
  Shape/length errors are invalidArguments. Preserve the existing write decoder
  and checkpoint comparison, rather than applying the changes-reader-only
  canonical/history rule to a different operation.

After shape/count validation, require current account Modify using the existing
application/tenant/principal/member/account relationships. No item result reveals
whether a private source or folder exists before that check. Check a supplied
state guard initially to avoid object work for an already stale call, and AGAIN
at the actual serialized write boundary after preparation. Either mismatch is a
method stateMismatch with no mail changes. Current access is rechecked before
semantic state errors; earlier actor-resolution errors keep their normal policy.

## Independent item validation and finite errors

Each value must be an object with only blobId,mailboxIds,keywords,receivedAt.
Use a per-item Value boundary so one wrong type or missing field does not reject
valid neighbors. Do not deserialize the complete batch into valid item structs.

| Field | Selected native input |
| --- | --- |
| blobId | Required protocol Id. Resolve only exact canonical u_UUID private upload handles for this actor, tenant and account, unexpired at checks. No e_,p_,d1_ origin expansion in this slice. |
| mailboxIds | Required nonempty object, at most100 distinct keys; exact canonical native UUIDs after the creation-reference step; every value exactly true; all folders must belong to this account. |
| keywords | Omission defaults to{}; explicit null invalid. Reuse current keyword rule: at most64 true entries, each nonempty <=128 UTF-8 bytes and an accepted IMAP Atom. No keyword grammar broadening. |
| receivedAt | Omission selects the default below; explicit null is invalid. Proposed explicit compatibility/precision policy is below. |

Invalid/missing/wrong/unavailable blobId,mailboxIds or keywords returns
notCreated[key].type=invalidProperties. Missing, foreign, expired, wrong-owner,
deleted or unsupported-source cases have the same safe blobId/folder error as
unknown references. Never reveal another principal's upload existence or hash.
No per-item notFound is produced for those properties. Unknown item members or
a non-object item also yield invalidProperties. No raw diagnostics are returned.

For known invalid fields, include properties in fixed order
[blobId,mailboxIds,keywords,receivedAt], with each present at most once and only
the fields actually known invalid. Shape validation can collect all such fields
without I/O. Unknown property names/non-object items may omit properties rather
than reflect arbitrary caller text. Do not load a blob merely to add more errors
to an already invalid item; runtime source/folder checks need report only the
specific invalid property they determine. Description is omitted.

Retain invalidEmail for existing bounded message/header/MIME shape rejection.
Preserve original bytes; do not repair/rewrite MIME or require a valid From,
identity or Send-as grant. Known malformed body transfer encodings that current
import retains for raw/header recovery remain importable; later full MIME reads
may still reject them. Existing EAI/Unicode behavior is retained.

A source individually larger than the16MiB object limit is an item tooLarge
before loading it. No overQuota/alreadyExists result is invented without the
corresponding selected policy: intentional duplicate imports remain allowed.
Unexpected database, integrity, missing backing object or object-port failure
is method serverFail, not a client property error. UID exhaustion and audit
failure also abort/roll back the complete batch. Finite method errors include
invalidArguments,requestTooLarge,accountNotFound,forbidden,stateMismatch,
tooLarge and serverFail; existing actor/capability/result-reference errors remain.

## Creation and result references

Keep ordinary method result references and their method-level failures unchanged.
For Email/import, resolve ONLY mailboxIds map keys using the current Request
createdIds plus successful earlier creates. Perform this inside the owning
per-item preparation boundary; bypass the old generic whole-method record loop
for this method. Pass the existing map read-only from JMAP, not through a new
client-supplied argument or an internal marker property in untrusted JSON.

An unresolved #creation key, a resolved non-folder/foreign ID, or two different
keys resolving to the same folder makes that item's mailboxIds invalidProperties.
It must not abort valid neighbors or silently overwrite one value. No local
dependency graph is needed because Email/import creates no Mailbox. Do not
resolve creation IDs in blobId,keywords,receivedAt or arbitrary text. Existing
Mailbox/set and all other reference semantics stay unchanged. The normal
successful-created-ID collector still exports each new Email ID for later calls.

## Bounded preparation, source integrity and cancellation

Prevalidate items and authorized source associations using fixed columns only:
upload ID,account,tenant,principal,hash,size,expiry. Precheck destination ownership
so an invalid folder does not require object work, then recheck it under the final
write lock. The current account-level permission model is retained.

Proposed call limits, advertised numerically outside preview.features:
maxImportSourceBytes=16777216 and maxImportWorkBytes=67108864. Existing Core
maxObjectsInSet=100 remains the item-count bound; existing import/method
advertisement is sufficient, with no new feature flag or SDK transport.

The16MiB source limit is registered-size ADMISSION before I/O and a bound on
successful validated sources, counting distinct hashes once. Identical hashes
with inconsistent declared sizes fail serverFail. Load each distinct hash at
most once and verify its existing immutable-object integrity plus exact size
IMMEDIATELY, before processing/caching it or starting another load.
Independent origin authorization/expiry is never deduplicated by hash. Same hash
cannot turn another principal/account's handle into an authorized source.

The existing ObjectStore.load bounds each object to16MiB, but has no caller-
remaining-byte argument. With a deliberately size-corrupt database association,
one failing load can exceed the declared remaining allowance before the size
mismatch is detected. Abort immediately with method serverFail, no subsequent
loads and no mail writes. Do not claim a new hard aggregate transport limit for
that failure path or silently expand the object port. Ordinary valid sources
must still pass aggregate registered-size preflight before any load, and their
validated total must fit the advertised limit. A stronger transport seam would
require a separate selected contract.

One cumulative work budget covers all MIME preflight/header/metadata processing
and retained/cloned variable JSON/text across the call. Process a distinct hash
once where safe, but charge each retained per-item metadata/fact clone; logical
items still receive independent mutable records. Reuse/factor existing bounded
helpers with the shared remaining budget rather than resetting it per item or
hash. Preserve their successful output semantics. Charge before growing bounded
collectors/decoding buffers, not only after allocating them; the implementation
must demonstrate that boundary without replacing the legacy operational parser.
Existing header64KiB/1024-line per-block,512-part/root0-depth30 limits remain.
No remote-resource fetching or recursive attached-message expansion is added.

Aggregate source/work overflow is method tooLarge before ANY mail write; no
partial created result is returned. Existing uploaded bytes/handles remain.
Malformed per-message structure can fail that item while valid neighbors proceed;
exhausting the shared call budget cannot become a per-item success/omission.

Retain the shared owned object-capacity lease through asynchronous loading AND
blocking metadata work, including after awaiting-task cancellation. No detached
blocking work releases its permit early. Cancellation before final writes makes
no mail change; cancellation/connection loss during commit remains an uncertain
outcome to reconcile, never permission for an automatic resend.

## Final transaction, atomicity and states

At the final serialized account Modify boundary, recheck the optional state guard.
For each prepared item lock/re-read its exact upload owner/account/tenant plus
hash/size association and require expires_at>clock_timestamp(), not merely the
transaction-start time. An expired/deleted/retargeted handle fails that item's
blobId; do not insert metadata derived from a superseded association. Lock/check
the complete folder set again. Existing grants are authoritative after all I/O.

Use an item savepoint inside the existing outer transaction for each actual
insert. Roll back that item for a known client error; unexpected SQL/constraint,
audit or UID failures abort the outer transaction. Do not catch every status<500
or classify an unknown database constraint as invalidProperties after partial
insertion. All successful item mail/membership/UID/thread/change/audit writes
commit together at the end; there is no earlier durable partial-success phase.

Allocate fresh logical Email IDs for every success, including same source twice
in one call or a later intentional call. Keep exact original bytes and independent
keywords/memberships/receivedAt; normal existing grouping may choose the same
thread. Permanent hashes may share immutable bytes, never mutable logical IDs.
No source deletion, submission job or permission copying occurs.

Return accountId,oldState,newState,created,notCreated. Native oldState is the
Email state at the FINAL serialized boundary; newState is its post-write state.
Do not report the earlier preparation state when unguarded concurrent writes
intervened. No-success/empty requests generate no journal entries, UIDs or audit
and return equal old/new states. Failures do not create fake Thread/Mailbox hints.

created and notCreated are disjoint and together cover every requested key exactly
once, independent of map iteration order. Return null for an empty map, including
both null on emails={}. Each success contains id,blobId,threadId,size; blobId is
the new canonical e_UUID for that Email, not the private u_ handle. Unexpected
fatal method failure returns no misleading success partition and rolls back mail
writes. Lost commit responses are uncertain: no import mutation UUID/journal,
implicit retry, hash/Message-ID deduplication or claim of exactly-once import.

## receivedAt: agreed explicit compatibility and precision

Keep accepted explicit non-UTC offsets as a NAMED preview compatibility extension,
matching existing SDK callers; do not silently narrow all inputs to UTCDate's Z.
Use the existing chrono decoder and normalize successful storage/output to UTC.
Keep zero fractional spelling accepted and normalize it on output. Retain the
EXISTING chrono serde DateTime<Utc> lexical decoder otherwise: no new T/z/space,
component-padding or offset-format restriction. Its accepted relaxed spellings
remain named preview compatibility, not an RFC UTCDate claim.

Apply an intentional precision correction: require normalized UTC year0..9999,
no leap-second representation, and an ORIGINAL fractional value exactly
representable in PostgreSQL microseconds. When a fraction is present in a string
accepted by that decoder, every decimal digit beyond the sixth must be zero.
Check the retained input string, not just timestamp_subsec_nanos: chrono drops
digits beyond its retained precision. Reject .1234560001 and .0000000001, even
when parsed nanos appear microsecond-exact. Accept arbitrarily long trailing
zeros within existing request bounds, e.g. .123456000000 and .000000000000.

Reject expanded YEAR SPELLING independently of normalized UTC year: a signed
year or more than four year digits is not accepted, even if +002000 or +000000
would normalize into range. Do not accidentally reject other existing decoder
extensions: leading/trailing whitespace and an accepted unsigned unpadded year
are not expanded spelling. Then check the normalized UTC year, rejecting an
otherwise in-range spelling whose offset crosses below0 or above9999.

Leap/submicrosecond/expanded-year values yield that item's
invalidProperties[receivedAt]. This deliberately narrows formerly accepted
lossy/extended values. Keep this import-specific original-string guard separate;
do not tighten copy's existing lexical/value behavior or any other Date path.
No SQL timestamp/schema, global decoder or old-row repair is selected.

Real Chrono0.4.46/SQLx0.9.1 binary PostgreSQL roundtrips prove year0000 through
9999, both offset boundaries and negative-epoch microseconds. Astronomical
year0000 persists through SQLx as PostgreSQL's BC representation and decodes
back exactly; this is not a claim that a PostgreSQL text literal with year0000
is accepted. UTC normalization crossing to -1 or10000 rejects before writing.
See the standalone evidence for vectors, retained failures and source hashes.

For omission, select the first/topmost parseable Received header in physical
header order, using the existing bounded ROOT block and canonical header Date
parser. Unfold and remove nested/escaped comments through the existing helpers
BEFORE choosing the terminal semicolon, then reuse the Date codec on its date
portion; a trailing comment's semicolon must not become the delimiter. Do not create another date
decoder. Scan in header order, not maximum timestamp order, so a later-listed
forged future date cannot outrank the most recent valid trace. Unparseable or
storage-unrepresentable entries are skipped. If none qualifies, use one server
clock_timestamp() captured at the final transaction for that call's fallback
items. No Date-header or MIME-body substitute. This is an explicit default repair
from the current always-import-time behavior; header bytes are never rewritten.
Trace dates are untrusted metadata and convey no identity, routing or access.

The standalone adapter reuses the exact existing unfold,without_comments,date
functions. Accepted vectors include a folded date after a prefix comment with
a semicolon, a nested trailing comment containing a semicolon, and quoted
prefix semicolons plus nested comments. Each yields
2024-01-02T01:04:05Z from Tue,02Jan2024 03:04:05 +0200. Unclosed comments,
missing delimiters and leap/unrepresentable dates are skipped. A later listed
2025 trace must not outrank the first valid2024 trace. These checks exercise the
proposed wiring of existing helpers, not an implemented import default yet.

Offset input acceptance and skipping unrepresentable trace dates remain explicit
preview exceptions, not a full standard UTCDate claim. Existing accepted imports,
stored timestamps, canonical bytes, thread keys and replay results are untouched.

## SDK subset and acceptance handoff

Keep importMessages' existing signature and raw method transport/capability path.
The SDK owner may move the inline implementation to an owning imports.ts helper,
removing the duplicate code from mail.ts and composing it in the existing factory.
Reuse current canonical account/folder validators and keyword rules. Typed
creation keys and opaque input/output blob IDs are protocol Ids1..255; this
expands the prior128 length subset while rejecting keys the raw method already
rejects. Keep states opaque and bounded to2048 UTF-8 bytes, with nullable
oldState. Preserve offsets and original request strings; no silent date or Id
normalization and no global Date-schema change. Other existing SDK lexical
restrictions remain its explicit typed subset rather than new raw-engine rules.

Bind the account and complete disjoint creation-key partition; reject unknown,
missing or duplicated outcome keys, duplicate created logical IDs, malformed
thread IDs/size and unsafe errors without throwing away valid partial results.
Keep blob IDs opaque bounded protocol IDs: do not derive/rebuild them from Email
IDs or require distinct blobs for independent logical copies. Independent
successes may share a thread. Preserve null maps
and optional safe properties metadata rather than inventing full Email fields.
Item errors admit invalidProperties,invalidEmail,tooLarge plus legacy native
forbidden/notFound for older responses. Optional properties is a unique array
of only blobId,mailboxIds,keywords,receivedAt; do not export descriptions or raw
server bodies. A valid partial result is returned without throwing away its
created IDs. Unknown unsafe/malformed response shapes remain invalidResponse.
When oldState is non-null, success must advance it; no-success must retain it.
Do not parse a guard into counters or assume its raw spelling equals emitted
canonical oldState while the existing write decoder still accepts aliases.
No retry, request splitting, resync, upload retry or new SDK operator API.

The scope, limits and date choices above are settled by joint agreement and the
standalone probes. Record this exact frozen revision and scope in issue5 BEFORE
runtime/schema edits.
Author/independent checks must cover mixed wrong-type/missing/unknown/expired/
foreign items, creation alias collision without neighbor loss, count/default/null
and deterministic error precedence, empty/all-failed state stability, EAI/exact
bytes/malformed-body recovery, independent duplicate flags, received date vectors,
one-load/shared-work limits, blocked-load revoke/expiry/hash-size change, cancelled
legacy work and state races. Exercise savepoint/client failure plus fatal UID/
audit rollback with unchanged journal/UID frontiers; preserve changes/Get tokens.

Use only disposable databases and a new synthetic SDK/S3 tenant. Keep current1560,
all existing fixtures/frontends and seven provider proofs unchanged until exact
independent source acceptance and a coordinated preserving handoff. No existing
tenant maintenance or real send; separate read-only seven-record verification
after the selected journey. Design approval alone does not qualify the runtime.
