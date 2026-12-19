# Isolated SES/S3 provider proposal

Status: development implementation contract for [issue6](https://github.com/krokhale/kurriermail-platform/issues/6),
after the reviewed query checkpoint `ae3dd3a`. The selected implementation and
its evidence are tracked separately; a contract is not successful Internet-mail
or production evidence.
The infrastructure template has its own independent review on PR9.

## Initial boundary

Bind one dedicated eu-west-1 SES identity, configuration set, receipt rule, queues
and storage namespace to one explicit development application/tenant. The domain
is engine-dev.kurriermail.com. Existing filesystem-backed mail/DAV metadata and
the us-east-1 receipt rules remain untouched. Start a new provider-fixture database
and object namespace; changing environment variables is not a storage migration.

Proposed first transport policy is **SES-all for that bound dev tenant**: even mail
to a local dev-domain address traverses SES and the receipt queue. Other fixtures
retain their existing internal delivery. This tests real receiving and supports
mixed local/external envelopes without pretending local PostgreSQL and remote SES
can commit atomically. A future local shortcut would need explicit durable leg
semantics; it is not silently included in this slice.

Auth, membership, Read/Modify and per-address Send-as remain the current kernel's
authority. Management identity never grants mail access. Sender From/envelope
must match a current authorized address in the bound domain and tenant. Inbound
system delivery is authorized by the authenticated provider instance, not an
invented human grant, and routes only to active addresses/accounts of that tenant.
Inactive/unroutable recipients are retained with an explicit quarantine outcome.
General tenant-domain ownership/provisioning and a multi-tenant Internet service
remain separate work; a verified hoster identity does not authorize arbitrary
workspaces to claim addresses in another workspace's domain.

## Configuration and storage

An owner-only local configuration file contains no credentials. Its versioned
fields are application, tenantId, expected AWS account/region, identity domain,
configuration-set name, receipt-rule ARN, inbound/feedback queue URLs/topic ARNs,
arrival bucket/prefix and permanent bucket/prefix. Reject inconsistent account,
region, domain, namespace or service endpoints before polling/sending. Validate
S3 expected bucket owner and SQS queue attributes against that configuration. Obtain
actual resource values from privately recorded stack outputs. No arbitrary endpoint
or notification URL is followed.

Use the official async AWS SDK, its standard credential/session refresh chain,
explicit timeouts and per-client retry configuration. SES SendEmail Raw uses max
attempts1; safe idempotent storage/read/queue calls have separate retry policies.
No private key/access-token fields, custom signing or provider diagnostic bodies
belong in engine configuration, responses, logs or Git.

Hosted storage is configured independently of optional SES. The owner-only
`KURRIER_ENGINE_OBJECT_CONFIG` file has `version:1`, `backend:"aws-s3"`,
`awsAccountId`, `region`, `bucket` and `prefix`. It can serve mail/DAV before a
tenant or provider exists. Without it, existing filesystem/local-S3 selection
retains its current behavior. Bootstrap the new S3 fixture and tenant through
management first; then enable the separate provider file and restart without
changing the stored object-backend identity.

Required `KURRIER_ENGINE_SES_CONFIG` keys in v1 are `version:1`, `application`, `tenantId`,
`awsAccountId`, `region:"eu-west-1"`, `domain:"engine-dev.kurriermail.com"`,
`transport:"ses-all"`, `configurationSet`, `receiptRuleArn`,
`arrival:{bucket,prefix}`, `inbound:{queueUrl,topicArn}` and
`feedback:{queueUrl,topicArn}`. Actual IDs/ARNs/URLs stay in the private deployment
record/config, never in this repository. No general provider-resource mutation API
is added by v1. Session advertises external submission only for the configured
tenant; ordinary unbound tenants retain internal transport.

The imported sync S3Blobs is a loopback/static-credential prototype, not the AWS
adapter. Introduce an async hosted object-store interface with a blocking adapter
around the existing filesystem/local-S3 implementation and a real AWS S3 adapter.
Native SQLite paths keep their current sync interface. Kernel/object operations
retain the current bounded concurrency and16MiB message limit. Do not block the
Tokio executor on network I/O or create a second mail store/permission path.
Full streaming/large-message capacity remains separately qualified.

Permanent objects retain content-addressed keys, conditional/idempotent publication,
readback integrity and a backend identity fence covering region/bucket/prefix.
Bound reads to MAX_BLOB+1 before allocation; never collect an unbounded S3 body.
Arrival objects exceeding the engine limit remain intact in arrival storage and
produce durable oversize/quarantine metadata, not truncated mail. S3 versioning
and source retention do not replace metadata backup/reconciliation.

## Additive PostgreSQL model

Names below are proposed before migration implementation. Applied migrations0001–
0006 stay unchanged. Store public provider metadata/digests, not credential-bearing
request bodies. Full notification bytes, when retained, belong in object storage.

| Record | Keys and durable contents |
| --- | --- |
| engine_provider_instances | UUID; application/tenant FK; stable external key; kind SES; immutable configuration fingerprint; bound domain/account/region; active flag. A changed namespace cannot silently retarget pending work. |
| engine_ingest_receipts | Unique provider-instance + SES receipt ID + bucket/key identity; pinned first observed source version/hash/size; envelope recipients and per-recipient dispositions; event digest/blob reference; pending/imported/partial/quarantined state; finite error/anomaly codes and timestamps. A different version/content for the same receipt is an anomaly, not a new delivery. |
| engine_ingest_deliveries | Unique receipt/account; resulting logical Email ID. Multiple aliases to one account create one copy; separate legitimate receipts stay distinct even with identical MIME or Message-ID. |
| engine_provider_attempts | UUID; submission/instance FK; monotonic ordinal; accepted source/envelope fingerprints; dispatching/accepted/rejected/uncertain state; lease/timestamps; provider request/message ID and finite error code. No request body or credential secret. |
| engine_provider_feedback | Unique instance + normalized event digest; SNS notification identity; provider message ID; attempt correlation tag; event/recipient outcomes and event time; processed/orphan/conflicting state; original event blob reference. |

Extend submissions additively with transport/provider-instance references and clear
provider outcome fields. Existing internal jobs/results remain compatible. Store
canonical Sent bytes independently of SES wire transformations; no accepted Email
or thread ID changes. Wire Message-ID aliases may be added to the existing scoped
thread-key index only from authenticated provider evidence, with the same subject
namespace/late-bridge constraints.

All table primary IDs are UUIDs. Provider-instance application/tenant use the
existing composite tenant/application FK; receipt/attempt/feedback rows carry the
instance/tenant composite FK. Deliveries use receipt/account uniqueness and the
existing account/tenant FK. Their historical logical Email ID deliberately has no
live-Email FK: deleting mail must remain possible, and receipt replay must not
resurrect it. Attempts use submission/tenant FK and unique submission/ordinal;
configuration/byte/envelope/event fingerprints are64 lowercase hex SHA256 strings.
Bound opaque provider IDs/keys and JSON payloads at the adapter boundary. Error
codes are finite checked enums. Event content references are immutable blob hashes.

## Inbound queue transaction

1. Poll only the configured SQS queue through the authenticated AWS client. Validate
   the SNS Notification wrapper's exact topic and payload limits; never fetch its
   SubscribeURL, signing-certificate URL or a payload-supplied resource URL.
2. Validate the SES receipt/domain, envelope recipients and exact configured arrival
   bucket/prefix. Pin the first observed source version in the receipt and read that
   exact version on retries; detect later key/version/content conflicts as anomalies.
   Read the source object/version through S3, preserving original
   bytes. Use envelope recipients rather than To/Cc/Bcc as routing authority.
3. Publish/read back immutable permanent bytes before mail acknowledgement. Within
   one serialized tenant/receipt transaction, recheck current routes, insert all
   account copies/UIDs/changes/audit and delivery keys, then mark the receipt outcome.
   Per-recipient outcomes are delivered, unknownAddress, inactiveAddress,
   inactiveAccount or tenantInactive, with account/Email IDs only for actual routes.
   All valid recipients can commit while unknown/inactive recipients are recorded
   as quarantined; imported means all recipients routed, partial means both routed
   and quarantined, and quarantined means no account copy. Multiple aliases to one
   account point to the same deduplicated copy.
4. Delete the SQS message only after durable commit. Duplicate events replay the
   receipt without another delivery. Infrastructure failures retry; invalid/oversize/
   unknown-route events get explicit retained quarantine/DLQ treatment. Extend
   visibility while bounded work is active. Arrival reconciliation covers queue
   expiration and notification gaps; no automatic source deletion in this slice.
   Replays return the committed dispositions and never automatically deliver to
   routes activated later. Explicit administrative reprocessing is separate work.

Destination validation uses each authoritative SES envelope recipient: normalize
the supported ASCII address form and require its domain to equal the configured
dev domain exactly. Never derive routing/domain permission from untrusted MIME
From/To/Cc. Invalid/out-of-scope recipients get a retained per-recipient disposition;
they do not redirect valid recipients to another tenant.

Virus FAIL is retained quarantine with malwareDetected and no account copy. Missing,
unknown or failed virus scanning is retained quarantine with scanUnavailable. Spam
FAIL or uncertain spam scanning routes otherwise valid recipients to the protected
Junk mailbox with `$junk`; Spam PASS routes to Inbox. Store the trusted verdicts
as metadata. SPF/DKIM/DMARC verdicts are recorded, not an additional v1 routing
authority or automatic rejection rule. No quarantine bytes are silently deleted.

## Outbound attempt and uncertain acceptance

Queue acceptance and the selected Drafts→Sent update remain one local transaction.
An immutable attempt is committed before provider I/O, after rechecking current
tenant/account/sender grants and accepted sender address value. Do not keep database
locks across an SES network request. A durable claim permits one sending worker.
Authorization linearizes at this final claim transaction: revocation prevents
future claims/retries and further client commands, but cannot unsend an already
authorized in-flight network attempt. Prepare bytes/client configuration before
claiming so the claim-to-I/O interval stays short and bounded.

Send one Raw request with explicit envelope destinations, Bcc-stripped recipient
bytes, the dedicated configuration set and a random attempt correlation tag. The
SDK makes no hidden send retry. A successful response records provider acceptance,
not recipient delivery. Known definitive rejection can fail or back off according
to a finite policy; a timeout/lost response/process death is uncertain unless
authenticated feedback proves acceptance. An expired dispatch lease never blindly
resends. Credential/grant restoration or mutation replay never revives terminal
or uncertain work; an explicit new send intent is distinct.

SES can replace Message-ID/Date. Preserve canonical Sent bytes, provider API message
ID and actual observed wire Message-ID as separate values; do not invent a wire
header from the API ID. Feedback may precede the API response: the committed attempt
tag allows correlation under the same serialized state machine. Reconcile duplicate,
out-of-order and conflicting events without replacing newer facts with older
ones. Preserve later bounce/complaint facts even after a delivery notification;
SMTP acceptance is not proof that no later negative feedback can occur. A historical
delivery-delay fact at or before that recipient's SMTP-acceptance timestamp is
resolved by acceptance; each recipient fact retains the latest observed timestamp
of its own kind, so reordered old notifications cannot erase newer recovery or
renewed delay evidence. Retain both facts, but it no longer blocks delivered. A
later delay remains an unresolved issue until later acceptance proves recovery.
Unmatched feedback is retained as an orphan for reconciliation, not discarded.
Completion/feedback runs as the configured provider's system operation, even after
membership/account removal or suspension. It appends historical acceptance/outcome
facts without restoring user access, rerouting mail or sending again. Only a new
dispatch claim requires the current human sender's live grants.

## SDK-visible status and qualification

Keep the SDK as the stable product interface. Add explicit transport/provider status
without claiming standard JMAP submission completeness. Expose queued/dispatching,
providerAccepted, delivered, failed, uncertain and recipient-specific bounce/complaint
outcomes. Multi-recipient partial outcomes must remain visible. Supplying a user ID,
resource ID or provider configuration never grants mail access. Management/provider
credentials remain server-side; arbitrary caller-selected provider resources are not
an API feature. Existing local internal results retain their shape.

For SES, the existing delegated EmailSubmission/get preview returns the following
discriminated `kurrierDelivery` object; standard deliveryStatus stays null until
its RFC semantics are separately implemented:

```ts
{
  transport: "ses";
  status: "queued" | "dispatching" | "providerAccepted" | "delivered"
        | "deliveryIssue" | "failed" | "uncertain";
  errorCode: string | null; // finite allowlist, no raw provider description
  providerMessageId: string | null; // opaque API value, not a fabricated wire ID
  providerAcceptedAt: string | null;
  recipientResults: Record<string, {
    smtpAcceptedAt: string | null;
    bouncedAt: string | null;
    complainedAt: string | null;
    delayedAt: string | null;
    rejectedAt: string | null;
    errorCode: string | null;
  }>;
}
```

`recipientResults` contains every normalized accepted envelope recipient from
queue acceptance onward, with null facts until evidence arrives. It never contains
non-envelope recipients. Feedback updates only matching entries; an unknown
recipient is retained as a conflict, not appended to the accepted envelope. Pending
recipients remain visible even when another recipient already has a delivery issue.

`delivered` requires positive provider SMTP-acceptance facts for every envelope
recipient and no bounce, complaint, rejection or unresolved delivery delay; it never means a human read the message. Any later
bounce/complaint/reject fact produces deliveryIssue while retaining prior positive
facts and individual outcomes. A definitive pre-acceptance rejection is failed;
unproven acceptance is uncertain. Authenticated late proof may advance uncertain
to accepted/delivered without another send. Polling/reconciliation never retries a
send. Original internal transport results remain byte-for-byte API compatible.

The frozen SES public error-code allowlist is permissionRevoked, senderUnavailable,
domainNotReady, providerThrottled, providerRejected, providerUnavailable,
acceptanceUncertain, recipientBounced, recipientComplained, deliveryDelayed and
internalFailure (or null). Unknown provider descriptions never become public codes.
Internal transport retains its existing permissionRevoked/recipientUnavailable set.

The ingestion-only code allowlist is sourceMissing, sourceConflict, objectTooLarge,
invalidMessage, malwareDetected, scanUnavailable, receiptUnroutable, tenantInactive,
notificationInvalid, configurationMismatch, storageUnavailable and internalFailure.
Recipient dispositions additionally distinguish invalidRecipient and outOfScopeDomain.
These are checked finite enums in storage; no arbitrary provider error body is stored
as a code. Public status schemas change only with an explicit versioned contract.

The first SES-all profile permits envelope destinations only in the exact dev domain
or the selected SES simulator addresses success/bounce/complaint at
simulator.amazonses.com. Reject other recipients before queueing via invalidRecipients;
service-side sandbox verification alone is not permission to send to real people.
This is an explicit fixed v1 recipient policy, not an unannounced production relay.

Acceptance needs real dev S3 integrity/restart/fence checks; SES send→feedback and
Internet/SES receipt→S3→queue→mail reads; exact Bcc/privacy/thread aliases; duplicate/
reordered queue messages; interrupted attempt/commit and uncertain replies; revoked
grants/current routes; oversize/unroutable quarantine; queue visibility/DLQ/backfill;
and no raw content/addresses/credentials/provider diagnostics in operational logs.
Use verified dev addresses and SES simulator recipients. No customer delivery,
production access request, root-domain DNS change or store cutover is included.

References: [SESv2 SendEmail](https://docs.aws.amazon.com/ses/latest/APIReference-V2/API_SendEmail.html),
[receiving/S3 action](https://docs.aws.amazon.com/ses/latest/APIReference/API_S3Action.html),
[Rust credential providers](https://docs.aws.amazon.com/sdk-for-rust/latest/dg/credproviders.html),
[Rust retry configuration](https://docs.aws.amazon.com/sdk-for-rust/latest/dg/retries.html).


## Implemented development policies and remaining gates

The first dispatcher treats definitive service rejections as terminal failed jobs;
there is no automatic retry of a send in v1. Operators/users create an explicit new
intent after correcting a known failure. Dispatch timeout, an unparseable successful
response and an expired committed claim are uncertain, never retryable rejection.
The attempt tag can reconcile authenticated feedback before or after the API reply.

Readiness uses a bounded official ListEmailIdentities lookup (ten pages of100)
for the exact domain, DOMAIN type, sending enabled and SUCCESS status. SDK1.154's
GetEmailIdentity cannot deserialize the legitimate default MAIL FROM response when
its required status enum is absent. No response patch, invented status or credential
fallback is used. Idempotent readiness calls have three bounded attempts; sending
has one. Detailed DKIM/DNS evidence belongs to infrastructure verification, not this
list response. Startup also checks the actual STS caller account, arrival bucket
owner/region and queue ARN/topic/DLQ bindings.

The current queue worker extends visibility during processing, commits durable
receipts/feedback before acknowledgement and relies on the configured retained DLQ
for invalid notifications/transient failures after exhaustion. Automated arrival
bucket inventory/backfill, operator quarantine/reprocessing APIs, complete DLQ and
provider outage drills remain separate qualification gates. The raw source stays
retained. Full production routing, native PostgreSQL protocol access and throughput
qualification remain open.

A bare SES API/commonHeaders ID is not a wire Message-ID alias. After a real
controlled round trip demonstrated the relationship, authenticated receipt
processing may resolve an ACTUALLY OBSERVED valid Message-ID/References/In-Reply-To
token in the exact `eu-west-1.amazonses.com` domain. Its localpart must equal a
known accepted opaque API ID verbatim, for this provider instance and the original
sender account. The normalized subject must match a still-live original thread,
and exactly one eligible attempt must exist. Bind only that full observed token;
never construct an ID, alter stored provider IDs, match broad suffixes or infer
access from references. An already-bound token wins. No published Email/thread ID
is reassigned, and the first proof run's historical split remains unchanged.

This is a fixed, empirically qualified development adapter rule, not an AWS promise
about identifier formats. Unknown domains, ambiguous candidates, different accounts
or subjects and dead original threads fall back to ordinary threading. If a receipt
publishes before authenticated API/feedback association exists, it also uses ordinary
threading; later proof does not relabel it. There is no heuristic deferral, extra
attempt header or invented References ancestor. Proof-late first binding remains an
explicit limitation. A fresh deliberate real send/reply test qualifies the correction;
old accepted jobs are never replayed or resent for testing.

A pending receipt resumes its persisted original S3 version even if latest HEAD
now observes a newer version; retain sourceConflict as an anomaly and publish only
the pinned bytes. A changed receipt/key/event identity freezes an unfinished record
as explicit quarantine before acknowledgement. Completed dispositions remain frozen.
Missing pinned bytes are retained as sourceMissing quarantine; transient source I/O
retries without acknowledgement. A temporary HEAD failure is not itself proof that
the immutable source changed.

Migration0007 is additive and keeps existing internal rows/identifiers intact.
Once SES jobs exist, an older pre-provider binary is not a supported rollback for
that database: it does not understand provider status/transport. Stop new claims,
preserve receipt/attempt records, reconcile in-flight uncertainty and restore a
compatible forward version. Do not drop provider tables or reset metadata to
retry mail. No production migration or existing user-preview upgrade is implied.

[Provider checkpoint evidence](evidence-provider-2026-12-19.json) records the
explicit PostgreSQL fault-state and real S3 arrival probes, separately from
ordinary tests, HTTP/TLS regressions and pending real SES journeys.

Recipient fact timestamps preserve subsecond precision; same-second delay and
recovery must retain their true order. [Final bounded development evidence](evidence-provider-final-2026-12-19.json)
records that regression and the fresh real SES send/reply continuity proof.
