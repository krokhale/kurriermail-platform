# Engine SDK

`@kurrier/engine` is a server-only typed client for the management and delegated
JMAP contracts in [engine contract v1](../../docs/engine/contracts-v1.md) once
integrated. It owns HTTP/signing/schema adaptation, not product session validation
or mail persistence. Hosts must authenticate the actual user before supplying an actor.

Management and user delegation use separate Ed25519 keys, token kinds and audiences.
Assertions expire in 60 seconds; engine current grants remain authoritative. The SDK
refuses public HTTP, cross-origin Session API destinations and HTTP redirects.
Loopback HTTP requires an explicit test/development option. Private keys and client
credential secrets must never reach browsers except the intended one-time app-password
response to its authorized user.

Every management mutation takes an explicit stable idempotency key. No automatic
mutation retry is performed. A credential is prepared once in server memory before
sending and retained only for exact transport retries; never persist its plaintext
in an outbox. Lost browser response requires replacement/revocation.

JMAP calls discover standard or preview capabilities and refuse unsupported methods.
Each method selects its own capability: Mail, Submission, VacationResponse or the
explicit preview method list. A mixed batch declares all required capabilities;
standard Mail alone does not imply sending or a vendor reply method.
The preview advertises individual read/write/upload/download/event capabilities;
it does not imply complete standard JMAP Mail or Internet submission. UI must report missing features honestly. `mail.subscribe` uses authenticated fetch and a bounded SSE parser. Streams are
not automatically reconnected with stale actor context: the host re-verifies the
product session, discovers Session again and obtains a new assertion. Change hints
trigger canonical reconciliation, including after reconnect.

No mutable mail mirror
is introduced in product PostgreSQL.

`mail.getMailboxes`, `queryMessages`, `getMessages`, `messageChanges`,
`mailboxChanges`, `updateMessage` and `importMessages` validate the currently
implemented mail contract. Reads retain account/state/notFound and change paging.
The query ID order is independent of the get response order; hosts must preserve
the query ordering when composing a list. The web helper does this explicitly.
`getMessages` accepts at most 100 explicit IDs; query results can be larger and
must be paged/chunked by callers. MIME reads also have a 16MiB aggregate raw-byte
budget per call; use metadata summaries for lists and chunk full MIME reads. Separate query/get requests do not promise one
snapshot: messages can disappear between them.

Email queries and the seven-call mailbox page share one native result binder,
including complete query-to-Get partitions, ordered unique IDs and separate states.
The SDK keeps its default50 explicit while raw omitted/null query limits align at
the server cap. See [query binding and qualification](../../docs/mail-query-sdk.md)
for native limits, missing selections and the remaining integration gates.

Updates take an explicit Email state and surface method or item rejection rather
than treating HTTP200 as success. Imports return successful and failed items with
their creation keys; failed items do not discard successful imports. Error details
are reduced to safe codes. `cannotCalculateChanges` is explicit so hosts can perform
a full resynchronization. No helper silently retries a mutation. The raw `mail.call`
remains available for protocol batches and operations outside the typed facade.

`mail.setMessages(actor, session, accountId, {ifInState, update, destroy})`
adapts guarded bulk flag/folder changes and permanent deletion. It accepts at most
100 combined operations, canonical lowercase UUID targets, and the caller's frozen
Email state. It returns complete per-ID `updated/notUpdated/destroyed/notDestroyed`
outcomes; inspect every outcome because successful neighbors survive an item failure.
It never refreshes the guard, retries a request or generates an idempotency UUID.
An uncertain response requires reconciliation before another user intent.

Both `setMessages` and `updateMessage` validate whole `keywords`/`mailboxIds` maps
or single-child JSON Pointer patches, including `~0`/`~1`, and reject root/child
collisions. Keyword maps have at most 64 true-valued IMAP atoms; mailbox maps contain
1..100 true-valued UUID memberships. Removing a flag or membership uses a child
patch with null. The engine still validates resulting memberships and current grants.
The typed SDK requires escaping a keyword slash (`keywords/work~1urgent`); the raw
preview's literal unescaped-suffix behavior remains available only through `mail.call`.
This tighter validation also applies to existing `updateMessage` callers.
Both facades now share the same complete result owner. States are opaque,
well-formed UTF-8 within2048bytes; a guard alias need not echo as oldState, and
successful no-op patches need not advance state. Existing operation/root-map counts
are checked before nested parsing, and typed destination IDs are canonical.
See [bulk mail qualification](../../docs/message-mutations-sdk.md) for actual checks.

`pnpm --filter @kurrier/engine check` and `test` cover signing separation, actor
binding, transport uncertainty, secret-free diagnostics and capability/destination
checks. These fixtures do not prove real engine or external-client interoperability;
record actual integration evidence separately.

The `dav` client follows the independent Contacts/Calendar preview contract: explicit
collections, JSON summaries over canonical RFC resources, exact conditional ETags,
partial typed PATCH, raw creation, durable collection changes and bounded calendar
windows. Read labels retain arbitrary imported TYPE strings; typed replacements
accept the initial known labels. Valid raw events without explicit DTEND have a
nullable read summary and remain view-only; typed writes require an explicit end.
No native DAV/scheduling or DAV push capability is inferred.

`mail.identities`, `mail.saveDraft`, `mail.submit` and `mail.submission` adapt the
[draft/internal submission contract](../../docs/engine/submission-preview-contract.md).
Retain the same caller-generated mutation UUID and exact payload, including initial
state, for an explicit uncertain retry. Draft replacement uses Email state; optional
submission preconditions use EmailSubmission state. The SDK never invents a retry.
HTTP200 with `notCreated` is a rejection, not acceptance. Accepted result replay
returns original metadata; `mail.submission` obtains current delivery status.

`mail.getIdentities` and `mail.getSubmissions` retain `accountId`, opaque `state`,
`list` and `notFound`. Both accept null for all currently visible objects or up to
100 explicit canonical lowercase UUIDs; duplicate inputs are removed in first-input
order after the input limit is checked. Explicit IDs must form a complete, disjoint
response partition. Identity reads request all eight current fields; submission
reads request the existing minimal status projection. Result order may differ from
input-ID order. The existing `identities` and `submission` convenience methods retain their
return shapes and now validate exact account/ID binding.

The current engine requires Modify for Identity/get, filters by active Send-as
grants and hashes the actor-visible identity list for its state. More than 100
authorized identities yields `tooManyIdentities` even for a filtered request.
Submission/get requires Read and reports `requestTooLarge` for an all-object result
above 100 on the matching bounded-Get engine; `tooManyObjects` remains a safe legacy
code. Neither facade adds pagination, changes endpoints or notifications;
keep delivery polling bounded. These finite errors are preserved without private
diagnostics. See [read qualification](../../docs/submission-reads-sdk.md).

`mail.upload` defaults to `message/rfc822`; its optional final content type accepts
`application/octet-stream` for attachment bytes. Draft attachments supply their
media type and filename separately. Canonical MIME, jobs, shared Sent state and
recipient copies stay in the engine. No standard submission capability, provider
acceptance or external delivery is inferred from the internal preview.

`mail.getThreads`, `threadChanges`, `prepareReply` and `queryMessages` with
`collapseThreads` follow the [conversation contract](../../docs/engine/thread-reply-contract.md).
Thread notifications are included when discovered. A prepared reply contains
recipients, subject and ancestry, without quoting/sending or Bcc copying. Pass its
`inReplyTo`/`references` into `saveDraft`; retain them through replacement/retry.
The engine validates and builds MIME headers. Thread IDs and logical Email IDs
remain immutable; existing singleton conversations are not destructively regrouped.

The selected canonical-cache extension adds optional `PreparedReply.replyContext`
and `DraftInput.replyContext`, mapping the bounded public parent ID to the engine's
per-created-Email `kurrierReplyContext`. Explicit null clears context; omission on
replacement allows server inheritance. `mail.getDraftReplyContext` reloads only the
ID-bound context/state/notFound metadata without a MIME request. Explicit reads or
writes require `preview.features.replyParentContext` and preview negotiation even
beside standard Mail. Keep the entire original intent frozen across uncertain
retries. This is a local bridge with explicit remote namespace limits, not a
thread merge or authorization token. See [the qualified SDK contract](../../docs/reply-context-sdk.md).

`mail.call` accepts optional `{createdIds}` as its fourth argument, including an
empty map to request the updated bindings. It forwards result-reference arguments
unchanged and retains all response tuples, including implicit responses. Creation
keys/values use the engine's bounded JMAP ID syntax; a requested map missing from
the response is an uncertain invalidResponse, never grounds for an automatic replay.

`queryMessages` follows the [tested query contract](../../docs/engine/query-contract.md):
bounded boolean/header/thread-keyword conditions, signed positions/anchors, supported
comparators and explicit limits. It does not offer body/full-text search. The SDK
rejects unsupported typed inputs before transport and leaves raw protocol calls
available for explicit compatibility handling.

`mail.getMailboxPage` obtains a first page (default50, maximum100) of collapsed
newest-first mailbox conversations, metadata/counts and whole-thread unread/starred
cues in one request containing seven ordered methods. It uses result references and
thread predicates; discover advancedQuery/resultReferences before using this helper.
The newest Email's flags remain that Email's own flags; conversation cues include all
live members, including members in other folders. It is an ordered read batch, not
one atomic snapshot. Do not use the first-page flag algorithm with arbitrary offset
pages or alternate sorts; that needs a separately agreed contract.

`mail.submission` also validates the agreed [SES development delivery contract](../../docs/engine/ses-dev-contract.md).
Internal delivery keeps its existing shape. SES delivery distinguishes queued,
dispatching, providerAccepted, delivered, deliveryIssue, failed and uncertain.
Opaque provider IDs do not identify RFC Message-ID headers. Recipient acceptance,
bounce, complaint, delay and rejection facts coexist; a later negative fact does
not erase an earlier SMTP acceptance. Every accepted envelope recipient must have
an entry from enqueue, including those still awaiting feedback.
A `delivered` label contradicting missing acceptance, terminal negative recipient
facts or an unresolved later delay fails validation. A later SMTP acceptance can
resolve a delay without erasing its history. Clients must not show an unsupported
successful outcome.

The client-safe `@kurrier/engine/types` entry exports `deliveryProgressSchema` and
`deliveryPending` for bounded read polling. The progress DTO omits the opaque
provider ID and provider-acceptance timestamp. Polling can reconcile pending
recipients and uncertain acceptance; it never submits or automatically resends.
The status schema and controlled fixtures do not qualify actual SES delivery or
permanent S3 storage. Those require the separate isolated engine/provider journey.

## MIME structure and attachment preview

The MIME SDK follows the [bounded engine contract](../../docs/engine/mime-parts-contract.md)
and is qualified through real SDK/S3 and browser download journeys. `getMessageSummaries` and the
mailbox page helper send explicit metadata properties, excluding all MIME/body
fields. Use this summary DTO for lists and conversation navigation: default
`Email/get` includes part data and can require canonical object reads.

`getMessageStructure` requests one Email's full recursive `bodyStructure`, explicitly
including `subParts`; ordered raw part headers are opt-in. Its response parser bounds
depth and part count before recursive validation. MIME-aware selected-message reads
preserve stable leaf blob IDs; multipart nodes are not downloadable. The engine
retains its bounded body-value preview, which is separate from exact decoded bytes.

`downloadPart` requires discovered attachment support, a scoped opaque part ID and
bounded filename/type metadata. It uses the same authenticated, origin-checked
Session download template; no public S3 URL or new mail authority is introduced.
The host must verify the product session and workspace eligibility first. The engine
independently checks current Read rights and the live Email/blob association after
object I/O and decoding. Missing/deleted parts and revoked access deny stale links.

The web broker resolves a part from the selected Email rather than trusting a
submitted filename or type. It derives a bounded Unicode basename and forwards only
attachment disposition, content type, no-store and nosniff. The reader exposes
ordinary download links without HTML, inline CID or remote-resource rendering.

The selected-message reader retains a newly authorized summary when a known MIME
decode/size error prevents body display. It does not substitute cached content on
authorization or storage errors. Exact original-message recovery remains available
through the raw SDK download even when a known transfer encoding is malformed.
Known quoted-printable decoding is strict; unknown transfer encodings retain raw
part octets. Body-value previews normalize CRLF to LF and retain their 64KiB server
budget; downloaded parts retain exact decoded octets, including CRLF.

The [MIME integration evidence](../../docs/evidence/mime-integration.json) separates
27 SDK fixtures, three focused app read/filename tests, real SDK/S3 behavior and
actual desktop / 390px downloads. Binary, text and genuine empty files were compared
against expected bytes; Unicode filenames survived actual browser downloads. The
browser check used the light theme; complete standard MIME decomposition, HTML
rendering, streaming and hosted native-client parity remain outside this slice.

## Cross-account copy and guarded move

Copy timestamp overrides retain the existing UTC ISO subset and require exact
microsecond precision in the original string, a nonzero written fraction and at
most40 characters. Extra zero tails remain valid; invalid input sends nothing.
See [the precision correction](../../docs/copy-date-precision-sdk.md) for its
separate qualification status and unchanged import/replay policy.

`mail.copyMessages` follows the [two-phase copy contract](../../docs/engine/copy-contract.md).
Supply different source/target accounts, explicit target mailbox memberships and a
stable caller-generated `mutationId`. Moving also requires a frozen
`destroyFromIfInState`. Keep the entire request unchanged for an explicit uncertain
retry; the SDK does not refresh state, generate another intent or retry writes.
The replay extension requires discovered preview `crossAccountCopy` support even
when standard Mail is available. Raw standard `Email/copy` remains available through
`mail.call` without that extension.

The result is `{copy, cleanup}`. Successful target IDs and per-item failures remain
in `copy` even when subsequent source cleanup fails. `cleanup` is null when no
cleanup was requested or no copy succeeded; otherwise it retains either the
implicit `Email/set` result or its separate method error. A cleanup error never
means the target copy was rolled back. Do not retry with a new mutation ID to
recover from an uncertain response, or report a move complete without checking
cleanup. Responses are account-bound, partitioned against the requested items and
reduced to agreed safe errors.

Copy shares canonical immutable bytes while assigning new target Email/blob/part
identifiers and using target-local threading. It does not grant permissions, send
mail or infer target folders. Current source Read and target Modify still apply on
replay; deleting originals additionally requires current source Modify and a live
destination copy. A grant-denied replay by a resolved active actor privately
terminates only its exact pending cleanup, while still returning no copy metadata.
Membership failure before actor resolution leaves the receipt untouched. If access
is restored, an explicit authorized same-intent retry can resume that pending
cleanup. The [copy integration evidence](../../docs/evidence/copy-integration.json)
records 34 SDK tests, assigned peer review and an actual SDK/S3 journey covering
raw/decoded bytes, partial results, replay, date precision, guarded cleanup and
current access. The backend has separate independent HTTP/PostgreSQL and phase
recovery evidence. `pnpm test:copy` uses the configured private test environment
and creates only new synthetic resources; it never submits mail. No copy UI or
external JMAP client qualification is claimed.

## Attached-message parsing SDK

`mail.parseMessages` follows the [Email/parse contract](../../docs/engine/email-parse-contract.md).
It requests an explicit complete projection into `ParsedEmail`, with null id,
threadId, mailboxIds, keywords and receivedAt. It never imports an Email or invents
a mailbox identity. The result retains the complete unique-input partition across
parsed, notParsable and notFound; account/blob bindings and descendant origins are
validated. The raw `mail.call` remains available for the protocol's default
17-property projection or explicit empty property lists.

Body structure includes full recursive subParts, while nested message attachments
remain opaque until explicitly parsed. `includeHeaders` opts into ordered raw
headers. The typed options forward body-value requests and valid RFC UnsignedInt
limits; a larger requested limit cannot enlarge the engine's 64KiB preview cap.
Normal metadata-only mailbox reads remain unchanged.

Existing p_ part IDs retain their meaning. Derived d1_e_ and d1_u_ IDs retain the
original Email or uploader-private source, including explicit message boundaries.
The SDK validates canonical paths, at most eight boundaries, 31 total numeric
segments and 255 bytes. It uses only returned IDs for downloads, requires discovered
support and never derives a new downloadable token. Uploader privacy, expiry and
current Read enforcement remain engine responsibilities across I/O and decoding.
Parsing/downloads do not renew temporary upload lifetimes.

The [parsing evidence](../../docs/evidence/parse-integration.json) records 41 SDK
fixtures, package/application types, assigned independent review, 85 engine HTTP
regressions and real SDK/S3 nested-message qualification. That journey covers
private/shared origins, large attached EML, binary/empty/Unicode/CRLF downloads,
revocation, deletion and unchanged mailbox state from parsing. All seven earlier
SES jobs retain their outcomes and canonical hashes with zero new sends.
`pnpm test:parse` creates only new synthetic resources and performs no submission.
No parsing UI or complete standard Mail capability is claimed.

## Canonical header projections

`mail.getMessageHeaders` and `mail.parseMessageHeaders` follow the agreed
[header projection contract](../../docs/engine/header-projections-contract.md).
The SDK facade and matching engine pass actual SDK/S3 qualification, recorded in
the [revisioned evidence](../../docs/evidence/header-integration.json). Both helpers
require discovered `headerProjections` support or standard Mail and request only explicit root fields.
They do not request MIME bodies or turn a header projection into a full Email DTO.

Selectors take `{name, form?, all?}` with Raw as the default form. The other forms
are Text, Addresses, GroupedAddresses, MessageIds, Date and URLs. The SDK emits
explicit `header:Name:asForm[:all]` properties and preserves name/key casing.
Returned `fields` retain the requested form and occurrence mode alongside the
validated value. All-occurrence array forms stay nested; null failures remain in
place. Date values preserve leap-second strings and offsets without normalization.
Exact repeated keys produce one DTO field in first-request order, while
case variants remain distinct. Duplicate selector inputs still count toward the
100-property wire limit, including the required id/blobId and optional headers.
The SDK's existing 4MiB JSON response limit still applies; chunk large projections
instead of treating the engine's 64MiB work budget as an SDK response allowance.

`{includeRaw:true}` opts into ordered root `headers`. Get results retain account,
state, id and notFound; parse results retain the complete source-bound partition
across parsed, notParsable and notFound. Values are validated, without decoding,
normalizing or repairing them in TypeScript. Form/name compatibility and current
Read/upload privacy remain enforced by the engine. Safe method failures propagate
without automatic retry or private parser diagnostics.

Use `mail.call` for dynamic selectors in MIME `bodyProperties` or native protocol
projections. The ordinary summary and convenience-field DTOs remain unchanged;
on schema9, format2 convenience fields use the canonical last-occurrence projector.
Legacy0/1 rows retain their earlier values until explicit scoped reconstruction.
The [canonical-cache qualification](../../docs/reply-context-sdk.md) covers that
transition separately; a header-projection read does not perform a backfill.
No new UI, send or full standard Mail claim is included.

`pnpm test:headers` uses the configured private test environment and a fresh
synthetic tenant. It imports/reads/deletes only test messages and never submits
mail. The evidence retains the initially failing leap-date, encoded-word and group
cases, their focused corrections, and all seven earlier SES hashes/outcomes with
zero new sends.

## Guarded mailbox mutations

`mail.setMailboxes(actor, session, accountId, input)` exposes the engine's existing
Mailbox/set operations as a typed result with all per-item outcomes. Supply a
frozen `ifInState` from Mailbox/get and at most 100 combined operations:

```ts
const result = await engine.mail.setMailboxes(actor, session, accountId, {
  ifInState: mailboxSnapshot.state,
  create: {
    child: { name: "Receipts", parentId: "#work" },
    work: { name: "Work", parentId: null },
  },
});
```

Creation dependencies are resolved by the engine. Check `created` and `notCreated`
separately; valid neighbors can succeed. Updates support name/parentId for UUID
targets, and deletion supports existing empty leaf folders. Default-role folders
are protected. The facade rejects duplicate deletions, update/delete overlap and
unsupported fields before transport. It preserves name whitespace, case and
normalization while checking the engine's 180-byte UTF-8 limit.

Results retain account, old/new state and each success/error map. Input/result
binding is complete and disjoint; untrusted descriptions are not returned. The
existing capability selector requires standard Mail or advertised Mailbox/set
preview support. This adds no capability, engine endpoint or application store.

Mailbox/set has no durable UUID replay journal. The SDK never retries a write or
refreshes a stale guard automatically. After an uncertain response or stateMismatch,
reconcile Mailbox/changes or fetch the current tree before deciding the next intent.
Raw `mail.call` retains general protocol/reference access. Subscription/order/role
writes, recursive message removal and complete Mailbox conformance are not claimed.
All 55 SDK tests and the assigned independent source review pass. The subsequent
actual SDK/S3 journey passed in 1.723s after cache integration: hierarchy and
partial results, stale guards, safe deletion, current permissions, stable message
IDs and exact bytes. The seven earlier provider proofs remain equal with zero
sends. See [source-attributed evidence](../../docs/evidence/mailbox-integration.json).

## Bound mail reads

Existing Mailbox, Thread, full/summary Email and MIME-structure Get helpers now
share the complete ID/result guard already used for Identity/Submission reads.
Typed accounts/targets use lowercase canonical UUIDs. Explicit arrays are limited
to100 before first-order deduplication; responses must bind to the account and
provide exactly one found-or-missing outcome per selected ID. Existing null/all
forms require unique lists and empty notFound. No signature, projection, retry or
typed null/all Email/Thread API is added. requestTooLarge remains distinct from
MIME tooLarge. See [the contract and qualification status](../../docs/mail-read-bindings-sdk.md);
86 owning fixtures/types, assigned independent review and the matching actual
SDK/S3 journey pass. Existing bytes, states and access denials are qualified, with
all seven previous SES proofs preserved and zero new sends.

`mail.queryMailboxes` and `mail.getMailboxListPage` add typed query access and an
ordered query/Get batch over the same folders and permissions. They retain separate
states and complete missing-ID outcomes, without automatic retries or pagination.
Preview discovery gates the completed query contract; existing Get and mailbox
mutation APIs keep their shapes. See the [mailbox query contract and
qualification](../../docs/mailbox-query-sdk.md). All95 owning SDK fixtures, package/
web types, independent review and actual SDK/S3 qualification pass. The selected
folder mutations preserve Email/Thread state and raw bytes; seven prior provider
proofs remain equal with zero new sends.

### Changes reconciliation

The existing `messageChanges`, `mailboxChanges` and `threadChanges` methods now
bind account/cursor/progress and returned-entry limits through one shared guard.
The optional 1..1000 limit sends 1000 when omitted. Lifecycle overlaps and list
order are preserved; Mailbox-specific count metadata has its own exported
`MailboxChanges` DTO. See [the changes contract and limits](../../docs/mail-changes-sdk.md)
for empty advancing pages, native uniqueness, resync errors and qualification status.
The isolated actual SDK/S3 journey and prior-seven-record preservation pass with
zero sends; [public evidence](../../docs/evidence/mail-changes-integration.json)
separates author, independent peer and engine checks.

### Import result binding

`mail.importMessages` keeps its signature and returns complete created/notCreated
outcomes with independent logical IDs. It validates the native typed inputs and
exact date precision without rewriting caller strings or resending a write.
See [the import SDK contract and qualification](../../docs/mail-import-sdk.md)
for partial results, private blobs, aliases, limits and uncertainty.
