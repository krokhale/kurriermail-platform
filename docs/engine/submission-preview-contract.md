# Draft and internal submission target

Agreed engine/application contract,18December2026, implemented and verified by
[forty-case evidence](evidence-submission-2026-12-18.json). The first transport delivers
only to active addresses/accounts in the sender's workspace. External/unknown
recipients fail before acceptance; no capture is presented as delivery.

The method shapes follow [JMAP Mail RFC8621](https://www.rfc-editor.org/rfc/rfc8621.html),
especially immutable Email content and section7.5's submission/implicit Email/set
behavior. They remain under the explicit Kurriermail preview capability; no full
Mail or standard submission capability is claimed. MIME composition will use
[Stalwart mail-builder](https://github.com/stalwartlabs/mail-builder) with the
existing parser/integrity checks rather than handwritten multipart encoding.

## Drafts

`Identity/get` returns current Read+Modify+Send-as identities for an account;
identity ID is the stable address UUID. An address ID alone authorizes nothing.
Arguments: `{accountId,ids:null|UUID[],properties?:string[]}`; maximum100 IDs.
Response: `{accountId,state,list,notFound}`. Identity fields are
`id,name,email,replyTo:[],bcc:[],textSignature:"",htmlSignature:"",mayDelete:false`.
Name is the account display name. Identity mutation methods are unsupported.

`Email/set` adds one plain-text draft create per call: `from,to,cc,bcc,subject`,
`textBody:[{partId:"text",type:"text/plain"}]`, `bodyValues:{text:{value}}`,
`mailboxIds:{<drafts UUID>:true}`, `keywords:{$draft:true}` and optional attachments
`[{blobId:<own upload ID>,type:<media type>,name:<filename>}]`. Display names may
be Unicode; addresses/envelopes are ASCII initially. Unsupported HTML, inline or
arbitrary MIME structures reject explicitly. Text is bounded to32KiB, at most10
attachments/8MiB decoded attachment bytes, whole MIME16MiB, at most50 recipients.
Address shape is `{email,name?:string|null}`. Subject defaults to an empty string;
To/Cc/Bcc and attachments default to empty lists. Exactly one from address and
one textBody part are required; bodyValues contains exactly that part's `{value}`.
Optional `$seen:true` is supported alongside mandatory `$draft:true`.

Attachment upload uses the existing upload URL with
`Content-Type:application/octet-stream`; SDK's message upload keeps its existing
message/rfc822 default. Upload bytes are opaque and private to principal/account
until referenced. The attachment create supplies its validated media `type` and
filename separately; the engine never infers an executable preview from the name.

Preview extension `kurrierClientMutationId` is a caller-supplied UUID, required
for draft creates and submission creates. It scopes to account/principal with a
method/body digest and metadata-only result, never a persisted request body.
Same intent retries return the original IDs/result; changed intent conflicts.
Current rights are checked before replay. Lost-response retries reuse this UUID.

Optional preview `kurrierReplaceDraftId` plus Email `ifInState` replaces a saved
draft atomically: create a new immutable Email and destroy the old draft only if
all new content/attachments validate and the state/old draft are still current.
The old draft remains intact on any failure. Email IDs identify immutable message
content; the UI updates its saved draft ID after a successful replacement. Ordinary
shared flags/folders remain existing Email/set operations.

## Submission

`EmailSubmission/set` initially supports exactly one create and no update/destroy,
future scheduling or cancellation. A create references `emailId,identityId` and
optional explicit SMTP-style envelope (`mailFrom:{email}`, `rcptTo:[{email}]`);
otherwise the engine derives recipients from To/Cc/Bcc and sender from Identity.
Set arguments are `{accountId,kurrierClientMutationId,ifInState?,create:{key:{emailId,identityId,envelope?}},onSuccessUpdateEmail?}`.
Get uses `{accountId,ids:null|UUID[],properties?:string[]}` (maximum100).
The supported success patch is exactly
`{"mailboxIds/<drafts UUID>":null,"mailboxIds/<sent UUID>":true,"keywords/$draft":null}`.
Request-side result references, arbitrary success patches, parameters in SMTP
envelopes, future `sendAt`, cancellation and update/destroy are unsupported.
The source From and envelope sender must match the current authorized identity.
No forged asserted identity or frozen token grants are accepted.
Validation rejection returns `notCreated[creationKey]` and no implicit Email/set;
HTTP200 alone is not acceptance. Account/current-access and state/precondition
failures remain method/request errors. Validation rejections do not create a
durable mutation/job record. Exact replay of an accepted mutation returns its
original metadata; clients then use Get for live terminal status.

Optional `onSuccessUpdateEmail` is keyed by `#<submission creation key>` and
supports the concrete Drafts→Sent / remove `$draft` patch. Queue acceptance,
that Email mutation, durable change state and audit commit atomically. The
implicit Email/set result follows EmailSubmission/set in methodResponses. No
automatic uncertain send replay; explicit resend uses a new mutation UUID.

`EmailSubmission/get` exposes current shared-account status. Standard
`undoStatus` is pending/final, alongside explicit preview
`kurrierDelivery:{transport:"internal",status:"queued"|"delivered"|"failed",errorCode}`.
Delivery status is independent of the Sent folder: Sent records an accepted
submission attempt, not confirmed recipient delivery. No provider acceptance or
external delivery is implied. UI wording must retain that distinction.

Accepted jobs snapshot immutable source/delivery blob references, envelope and
author identity independently of the source Email row. Deleting that Email never
cancels the accepted submission. Recipient wire copies remove Bcc headers while
the Sent/source bytes remain exact. Recipient aliases into one account produce
one Inbox copy, using a durable unique submission/account delivery key.

A Rust background dispatcher resumes durable jobs after restart. It rechecks
current principal/membership/Read+Modify/Send-as and recipient availability, then
commits every recipient Inbox copy, UIDs, change states, delivery keys, audit and
terminal job status in one transaction. Crash/transaction failure retries cannot
create duplicate copies. Revoked permissions or inactive recipient routes fail
without delivery. Accepted jobs outlive short delegated assertions; logout does
not undo accepted work. No real provider side effect occurs in this transport.

Submission Get is bounded to100 records. Its deliveryStatus is null until a
provider/DSN implementation supplies standard delivery metadata; the explicit
kurrierDelivery status is authoritative for this preview. No submission query,
changes or SSE type is advertised. Sender UI uses bounded Get polling until
terminal state; recipient arrival and Drafts/Sent changes use existing mail hints.
Operational dispatch success means a durable attempt was processed; canonical
job status distinguishes internally delivered from permission/route rejection.

Infrastructure/transaction failures preserve queued status and schedule bounded
exponential retry (up to256 seconds). Permanent permission or route failures are
terminal. Their original Sent entry records acceptance, never confirmed delivery;
there is no automatic Draft restoration or resend. Restoring rights/routes does
not revive a failed job. Explicit resend is a new accepted submission intent.

The dispatcher binds the current authorized address value to the accepted
envelope sender, in addition to checking the identity ID. Renaming that address
while a job is queued invalidates the old sender and ends the job with
permissionRevoked. Restoring the old address does not revive the job. A friendly
account display-name change leaves the accepted immutable message unchanged and
does not revoke address authority. The application freezes its complete draft
sender snapshot per retry intent rather than rebuilding bytes from renamed data.

## Persistence and qualification

Additive migration0005 will own digest/result mutation records, durable submission
snapshots/status/retry fields, recipient routes and delivery keys, plus the
EmailSubmission durable change type. Composite foreign keys bind account, tenant,
identity and principal; source/recipient logical Email IDs in history deliberately
survive Email deletion. No separate product mail/submission mirror.

Required evidence: actual SDK compose/save/replace/send/status, current grants and
per-address Send-as, attachment/Unicode/Bcc integrity, concurrent intent replay,
invalid recipient rejection, Drafts/Sent atomicity, crash/restart, transaction
failure rollback, retry without duplicate recipient copies and revoked queued
jobs preserving peers. New native PostgreSQL protocol ports and SES remain
separate qualification milestones; they must reuse this submission kernel.
