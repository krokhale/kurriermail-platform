# Bound Email/import results

The existing `mail.importMessages(actor, session, accountId, emails, ifInState?)`
method now has a concrete `imports.ts` owner, composed inside `createMailClient`.
Its former inline implementation is removed. `EmailImport`, `ImportMessagesInput`
and `ImportMessagesResult` are derived from its Zod schemas and exported publicly.
There is no second transport, store, registry, feature gate or operator endpoint.

The [frozen engine contract](https://github.com/krokhale/kurriermail-platform/blob/7e8d20881e6bb6e0135056dacf469c4be84eb7d8/docs/engine/email-import-contract-proposal.md)
was [recorded before code](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7866465435).
The matching engine89f implementation is independently reviewed. Its preserving
dev upgrade and actual SDK/S3 journey pass. Linked PR reports record final
readiness and merge outcomes.
[Public evidence](evidence/mail-import-integration.json) separates author and
independent checks, exact source revisions and preservation receipts.

## Typed input

The method retains its signature. Accounts and mailbox IDs use canonical issued
lowercase UUIDs. Creation keys and opaque blob IDs use protocol Id syntax with
1..255 ASCII alphanumeric/underscore/hyphen characters, expanding the old128
length bound. At most100 entries are admitted before the item schema clones
values. Empty input remains an authorized no-op, with no invented descriptor.

Each item has a blob ID,1..100 true mailbox memberships, optional true keywords
and optional receivedAt. Keyword validation reuses the existing bounded native
Set rule (64 entries,128-character printable ASCII IMAP Atom subset); mailbox
validation reuses the existing true-map/count rule with canonical keys. Structured
unknown properties, empty/false maps, unsupported references and malformed typed
values fail before transport. Raw `mail.call` retains the engine's per-item Value
boundary, creation references and native lexical extensions; a typed preflight
failure sends nothing rather than importing other neighbors implicitly.

Input blobs remain opaque to the SDK. The selected engine accepts only canonical,
current, actor/account-private u_ upload handles; unavailable/foreign/expired
handles fail without revealing existence. Other blob origins are not selected.
The SDK does not reconstruct blob IDs from Email IDs or authorize a source by hash.

An optional guard remains opaque and bounded to2048 UTF-8 bytes; it is sent
unchanged or omitted. No mutation UUID, upload, retry, split or duplicate detection
is invented. A response lost during commit is uncertain: reconcile explicitly.
Intentional repeated imports may create independent Emails with shared raw bytes
and thread membership.

The selected server admits at most16MiB of registered distinct-hash source sizes
and64MiB of cumulative processing/clone work. The SDK cannot infer those sizes
from opaque handles and does not split a call automatically. Aggregate overflow
precedes mail writes. This is a validated-source admission bound, not a new
remaining-byte transport interface: backing size mismatch aborts immediately with
serverFail and no later loads; the existing per-object read bound still applies.
The work budget is not a physical heap or throughput measurement.

## Dates and output binding

The existing typed ISO datetime subset keeps offsets and zero fractions. Request
strings are preserved. The new lossless subset rejects leap seconds, expanded
spelling, normalized UTC years outside0000..9999 and nonzero fractional digits
beyond six, including digits past the parser's nanosecond precision. Long exact
trailing zeros remain accepted. UTC-year validation uses whole seconds only;
no JavaScript millisecond conversion decides microsecond exactness or rewrites
the sent value. Raw native chrono whitespace/component extensions remain outside
the existing typed ISO subset. No other SDK or engine Date parser changes.

The matching engine derives an omitted timestamp from the first valid,
storage-representable Received trace in physical header order, or one final
transaction timestamp. These fields are untrusted metadata, not routing or identity.
Offset/zero-fraction compatibility and skipped unrepresentable trace dates are
explicit preview exceptions. Existing stored dates and raw bytes are unchanged.

Replies must match the account and provide complete disjoint created/notCreated
maps covering every input key. Created Email IDs are canonical and distinct;
threads may repeat, and blob IDs remain opaque and may repeat. Each success is
only the id/blobId/threadId/size descriptor; full Email fields are not fabricated.
Null maps are preserved. With non-null oldState, a success must advance newState
and an all-failed/no-op result must retain it. A write guard's spelling is not
required to echo as oldState: the existing write decoder permits aliases while
the server emits canonical state. The SDK never parses either string.

Item errors retain finite invalidProperties/invalidEmail/tooLarge and legacy
native forbidden/notFound types. Optional properties metadata admits only the
four unique known field names. Descriptions and extra server data are discarded.
A valid partial result returns its successful IDs without converting failures
into a thrown method error. Unsafe/missing/foreign/overlapping results reject as
invalidResponse. Method failures remain safe and explicit, including serverFail
mapped to unavailable; no helper automatically resends an uncertain write.

## Implementation and qualification boundary

Protocol Id, opaque byte-state and complete-partition primitives were moved from
existing owners to `method.ts` and reused. Existing changes, Core created-ID and
bulk Set behavior is preserved; current keyword/mailbox schemas are shared without
a global grammar change. Copy dates and all other date paths remain unchanged.

Owning fixtures cover frozen input/wire preservation, partial/legacy errors,
complete partitions/unique logical IDs,100-item bounds, canonical IDs/states,
precise/overflow/long date vectors, empty/null maps, progress, safe metadata and
method errors without retries. A preexisting partial-import fixture now uses an
unknown canonical mailbox ID rather than an empty map, retaining its server-side
failure/partial-result oracle under the stricter typed preflight. A first type
check on the new fixture union needed an explicit JSON-record annotation; it did
not change runtime behavior. Two inherited non-null warnings remain unchanged.

Independent exact-head reviews passed on the SDK runtime, complete qualifier and
matching engine89f. The unchanged464-line `pnpm test:mail-import` journey passed
in5740.820042ms (process6155.625ms) against actual S3. It checked the Session limits
before data, mixed item failures/private same-hash sources, EAI/exact bytes,
Received/default/precise dates, duplicates and alias guards, creation/result
references, malformed-body recovery, count/no-op/state stability and current
permissions. Its fresh synthetic tenant was disabled in finally. No sends or
maintenance occurred. A prior qualifier type error needed a true literal in its
shared membership fixture; unused import removed before execution.

The single preserving restart retained all32tables/247preexisting columns and all
nine migration records, four configurations and provider binding. A separate
read-only proof retained all7 prior SES records/statuses/canonical hashes/threads
(5delivered,2deliveryIssue) across two bound batches and individual wrappers, with
zero new sends. No UI, existing-tenant grants, schema, provider, infrastructure,
standard Mail/external-client or production claim follows. Final backend evidence
and engine-first normal main integration are tracked in the linked PR reports.
