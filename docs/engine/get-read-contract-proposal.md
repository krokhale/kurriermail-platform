# Existing Get methods: agreed bounded read contract

Joint engine/SDK agreement frozen before implementation; record this exact commit
and selected acceptance scope in issue5 before the first runtime edit. The
historical proposal filename preserves existing links.
Base main: `888c9ffdaeb99247866a8c8af2b4585530a19b9c` after the reviewed cache/context
pair. The development service remains at the qualified runtime; this document
changes no code, schema, data, capabilities or configuration.

## Selected boundary

Complete one consistent argument/result boundary for the existing `Mailbox/get`,
`Email/get`, `Thread/get`, `Identity/get`, `EmailSubmission/get`. Reuse current
projections, grants, state and canonical sources. No new endpoint, persistence,
cache repair, writer, retry, background task or UI is selected.

[RFC8620 section5.1](https://www.rfc-editor.org/rfc/rfc8620.html#section-5.1)
defines Get projections, unique results and count errors;
[RFC8621 section4.2](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.2)
defines Email defaults and extra body arguments. The preview exceptions below
remain explicit; this is not full standard Mail/submission or client qualification.

## Common arguments and identity

- Required `accountId`: a valid protocol Id string. Issued account IDs remain
  canonical lowercase hyphenated UUIDs. A syntactically valid non-native or
  noncanonical account token does not alias an account and yields accountNotFound;
  bad Id syntax/type/null yields invalidArguments. Current account-grant checks
  apply to native account IDs. No permission or existence information is added.
- Optional `ids`: omission or null means all eligible records under the limits
  below; `[]` means none. A non-null value must be an array of valid Id strings.
  Reuse the existing Id grammar:1..255 ASCII letters/digits/underscore/hyphen.
  Native object IDs remain canonical UUIDs; uppercase, compact or other valid Id
  tokens do not alias those IDs and are returned in notFound. Invalid syntax,
  non-string elements, wrong containers or nested nulls yield invalidArguments.
- Validate explicit ID container, member types and every Id's syntax first:
  any such malformed input yields invalidArguments, even if oversized. Only a
  fully well-typed and syntactically valid array is counted before deduplication.
  More than100 entries, even repeated entries, yields requestTooLarge. At most100 entries are
  processed once per distinct exact token. Valid unknown, deleted or other-account
  IDs are missing, without cross-account lookup or diagnostics.
- Optional `properties`: omission or null selects the method defaults below.
  `[]` returns only id for each found object. Strings must be supported exact
  property names or existing allowed Email header selectors; unknown/case-wrong
  ordinary names, wrong types or more than100 entries yield invalidArguments.
  Exact duplicate keys are emitted once; different-case header selectors retain
  their distinct requested keys and existing cumulative output charges.
- Unknown arguments are rejected, including an Email-only body argument supplied
  to Mailbox, Thread, Identity or Submission even when false/null. No shared loose
  Get deserializer silently accepts irrelevant flags. Validation occurs before
  data projection/I/O; current actor/session validation remains mandatory.

The outer JMAP Request object's forward-compatible unknown-field policy is a
different boundary. This slice does not tighten or complete that envelope policy.

This defines raw engine behavior. Public typed SDK helpers may deliberately
retain the narrower canonical-UUID input subset; they must state that choice and
validate returned account/IDs/partitions. They must not normalize UUID aliases or
retry. Existing result-reference processing still occurs before method validation.
Global creation-ID resolution expansion is outside this slice; unresolved `#id`
tokens are not valid literal Ids.

## Methods, properties and defaults

| Method | Accepted arguments beyond accountId | Default projection | Existing authorization |
| --- | --- | --- | --- |
| Mailbox/get | ids, properties | Existing11 Mailbox properties | Read |
| Thread/get | ids, properties | id,emailIds | Read |
| Email/get | ids,properties and the five body arguments below | Existing RFC24-property preview projection | Read, with current source/access postchecks for raw work |
| Identity/get | ids,properties | Existing8 Identity properties | Existing Modify plus current explicit Send-as identities |
| EmailSubmission/get | ids,properties | Existing11-property preview projection including kurrierDelivery | Read |

The exact default fields are:

- Mailbox: id,name,parentId,role,sortOrder,totalEmails,unreadEmails,totalThreads,
  unreadThreads,myRights,isSubscribed.
- Thread: id,emailIds; member IDs retain receivedAt ascending then UUID tie order.
- Email: id,blobId,threadId,mailboxIds,keywords,size,receivedAt,messageId,inReplyTo,
  references,sender,from,to,cc,bcc,replyTo,subject,sentAt,hasAttachment,preview,
  bodyValues,textBody,htmlBody,attachments. Do not implicitly add bodyStructure,
  headers or kurrierReplyContext. Explicit vendor context retains its feature gate.
- Identity: id,name,email,replyTo,bcc,textSignature,htmlSignature,mayDelete. Preserve
  current values, including preview array/default shapes; no identity-write or
  standard submission completeness claim.
- Submission: id,emailId,threadId,identityId,envelope,sendAt,undoStatus,
  deliveryStatus,dsnBlobIds,mdnBlobIds,kurrierDelivery. Keeping the existing vendor
  default is an intentional compatibility exception, not a new standard default.

Email-only body arguments:

- `bodyProperties` is non-null String[]; omission keeps the existing ten defaults:
  partId,blobId,size,name,type,charset,disposition,cid,language,location. Explicit[]
  projects empty part objects. Explicit subParts/headers/header selectors retain
  the current recursive projection and validation rules. Max100 entries; exact
  duplicates emitted once, no per-node/selector budget reset.
- `fetchTextBodyValues`, `fetchHTMLBodyValues`, `fetchAllBodyValues` are non-null
  booleans, default false. `maxBodyValueBytes` is a non-null UnsignedInt, default0;
  accept the full integer range0..9007199254740991, reject fractions/negative/null.
- For this Get field only, integer-token values retain the exact existing u64
  path. Decimal/exponent spellings such as1.0/1e0 use the **existing parsed JSON
  Number value**: require finite/nonnegative/integral/safe-range, then normalize
  once before GetArgs deserialization. No string coercion; negative zero is0.
  The existing decoder may already discard precision near2^53. Acceptance and
  the64KiB preview policy are checked against that represented value, not recovered
  raw-token precision. This is an explicit remaining preview limitation, not full
  standard numeric conformance. Raw-token exactness/global numeric-decoder audit
  stays separate; no float_roundtrip/arbitrary_precision feature, raw-token capture
  or Parse/query/serialization/idempotency expansion is selected.
- Those flags never force raw I/O when only metadata is requested. Body arguments
  are still validated if their projected body property is absent.
- Existing preview behavior remains: even0/large requested sizes retain the64KiB
  decoded preview cap; UTF-8 truncation and strict known-CTE errors remain. Selected
  raw/MIME/header work keeps16MiB aggregate source and64MiB work limits, owned
  cancellation leases, header bounds and current access/source postchecks. This
  slice does not silently implement unbounded standard bodyValues semantics.

Existing ergonomic SDK options may retain the documented positive <=65536-byte
subset; the raw engine accepts the full UnsignedInt range above. No new typed
null/all Email or Thread helper is selected in the companion SDK work.

Email/parse is not a Get method and keeps its separately agreed defaults, nullable
identity fields, empty-object projections and strict non-null optional arguments.
No fake full Email is synthesized from a header-only/summary projection.

## All reads, results and errors

After current account access is established, null/omitted IDs select at most101
eligible IDs to distinguish <=100 success from overflow. Count before heavy MIME
or projection work. Mailbox/Email count current records; Thread counts distinct
threads with a live Email, not reserved/deleted thread keys; Submission counts
account jobs; Identity uses current active authorized Send-as rows.

For null/all Email, capture the bounded selected IDs and conservative initial
Email state in the same authorized initial transaction. After raw I/O/CPU, recheck
current grants and each selected source association. Newly deleted selected
records are omitted, with all-read notFound still[]. Do not advance the returned
state past concurrent additions or mutations absent from the captured view;
/changes from that initial state must still expose those changes. This retains
initial-state semantics, not a cross-call snapshot promise. Missing/corrupt
backing objects still fail serverFail; storage failure is never disguised as an
absent all-read record.

More than100 all-read objects yields requestTooLarge, with no partial list.
Preserve the existing separate **Identity total cap**: more than100 authorized
identities yields tooManyIdentities before explicit-ID filtering, including[];
an explicit input count>100 still yields requestTooLarge first. This preview
exception avoids silently redesigning the current all-identity state fingerprint
or account identity policy. Document it as remaining standard Identity work.

Explicit-ID results emit found objects and missing tokens once, in first-request
order within each array. For all reads, notFound is empty; preserve existing
Mailbox/Identity UUID and Submission createdAt-descending/UUID order; new Email
and Thread all reads use UUID order. Clients must bind by IDs rather than order.
Always return accountId,state,list,notFound; id is always present in found objects.
The unique list IDs and notFound form a complete disjoint partition of explicit
inputs. Missing sources after existing post-I/O checks follow current missing-ID
behavior. Calls remain ordinary ordered reads, not a cross-method atomic snapshot.

Finite method error policy:

| Condition | Method error |
| --- | --- |
| Invalid/unknown arguments, properties, Id syntax or optional-value types | invalidArguments |
| Explicit ID count>100 or supported null/all result count>100 | requestTooLarge |
| Existing Identity total-authorized-identity cap | tooManyIdentities |
| Valid unavailable/inaccessible account | accountNotFound, preserving current grant policy |
| Existing current-operation permission denial | forbidden |
| Existing selected source/work limit | tooLarge |
| Existing malformed selected MIME | invalidData |
| Unexpected storage/database/source integrity failure | serverFail |

Add requestTooLarge to the method and SDK safe-error allowlists. Fix method routing
so existing finite tooManyIdentities is not relabeled serverFail. Keep legacy
tooManyObjects recognized safely for old-compatible callers, but the new Get
count path emits requestTooLarge. No change to unrelated Set/query count errors.
Never expose raw provider/storage/SQL diagnostics. Errors have no read-side writes.

## Capability and compatibility

Keep the same preview capability/method URIs. Advertise one Boolean
`preview.features.getAll=true` when Email/Thread omission/null support and the
complete five-method boundary are actually qualified. New typed null/all Email or
Thread helpers must require that flag; existing explicit-ID helpers and their
binding hardening can work with earlier previews. Existing Mailbox, Identity and
Submission null reads retain their established discovery and policy. No standard
Mail/submission capability is added. The getAll flag is agreed for the new
implementation checkpoint; this contract commit itself does not advertise it.

Behavior changes are explicit: Email/Thread gain bounded all reads; irrelevant
shared Get flags and explicit-null Email body options now reject; count overflow
uses requestTooLarge; duplicate missing IDs and UUID aliases become consistent;
property-array duplicates no longer fail merely because the allowed set is small.
No changes to canonical cache formats/facts, Date/query policy, stored bytes/IDs,
grants, submission jobs, replay receipts, changes or hints. No migration/startup
rewrite/reconstruction. No live fixture upgrade during design.

## Acceptance and handoff

Use fresh disposable tenants/accounts for HTTP/TLS/SDK cases. Cover all five
methods: omissions/null/[]/empty properties/default/duplicate and wrong-type
arguments, supported/unknown/case-sensitive properties, valid unknown and UUID
alias tokens, mixed/missing/foreign IDs,101 explicit entries including duplicates,
100/101 all boundaries and the retained Identity exception. Verify id-bound,
unique, complete/disjoint results and finite wire errors, including real HTTP200
error tuples. No automatic retry or fabricated payloads in the SDK.

Prove summary/metadata-only/[] requests avoid object I/O; default/selected MIME
retain byte limits, malformed-body behavior and post-I/O current grants/source
checks. Verify unchanged Email/Thread/Mailbox/query states, header conveniences,
raw/part/body bytes, frozen draft/copy replay and all seven prior provider records
through a separate read-only verifier with zero sends. Existing frontends and the
other runtime stay unchanged. No broader reconstruction, external-client auth,
native PG adapters, full-body/search/MIME creation, scale or production selection.

Include blocked null/all-read deletion plus concurrent new-Email acceptance:
the old selected set remains bounded, deleted selection disappears without
notFound entries, the returned state remains initial, and changes from that state
returns both the unseen addition and deletion. Separately test missing/corrupt
objects fail serverFail rather than disappearing silently.

Implementation may begin after the exact frozen commit and selected scope are
recorded in issue5. Assigned independent Rust and SDK reviews plus coordinated
record-preserving development handoff remain required. This contract commit has
no runtime/schema/data effect.
