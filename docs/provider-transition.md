# Provider transition reference

The original filesystem/internal-delivery preview remains unchanged. A separate
synthetic development workspace now uses private permanent S3 storage and real SES
sending/receiving in eu-west-1. [Infrastructure PR9](https://github.com/krokhale/kurriermail-platform/pull/9)
contains the dedicated buckets, identity, DKIM/MX, receipt rule and inbound/feedback
queues. [Engine PR11](https://github.com/krokhale/kurriermail-platform/pull/11)
implements the bounded object store and durable provider processing;
[application PR10](https://github.com/krokhale/kurriermail-platform/pull/10)
integrates the server SDK and delivery reader.

The [engine provider contract](engine/ses-dev-contract.md) defines configuration,
durable attempts/receipts, recipient outcomes and uncertainty. This qualification
binds one application/tenant to `engine-dev.kurriermail.com` and the selected SES
simulators. Every submission from that bound tenant uses SES, including dev-domain
recipients. It does not enable arbitrary recipient domains or general tenant domain
provisioning. No merge, production deployment or existing-store cutover occurred.

## Qualified development journey

Seven distinct synthetic send intents were accepted, without automatic resend.
The first four proved delivery, canonical Sent-byte preservation, recipient Bcc
removal, bounce and complaint feedback. They exposed SES wire Message-ID rewriting
that initially split a conversation. Those original records and IDs were retained.
After the bounded correlation correction, two new deliberate intents proved the
received copy and an actual reply join the original sender's conversation, with
canonical bytes unchanged. The final browser intent proved sign-in, saved-draft
persistence after reload, one send, terminal delivery, Sent/Inbox conversation
navigation and removal from Drafts.

Correlation uses authenticated, actually observed full RFC Message-ID/reference
tokens associated with a known provider attempt, sender account, normalized subject
and live original thread. It never constructs a Message-ID from an opaque SES ID.
The demonstrated SES wire domain is an adapter compatibility boundary, not a
provider-wide format guarantee. If mail is published before association proof is
available, ordinary threading wins; later evidence does not relabel existing Email
or Thread IDs. The first four proof records retain their historical split.

The delivery reader was checked on desktop and a 390px phone for accepted recipients,
bounce, and acceptance plus complaint. The new browser send completed before the
first status observation; this run does not establish a visibly observed
queued-to-delivered transition. Read-only final SDK checks after the engine precision
update preserved all seven canonical hashes, delivery outcomes and the browser
conversation. See the [application evidence](evidence/provider-integration.json) for
exact revisions, independently reviewed boundaries and reused checks. Synthetic
screenshots are captured outside Git; PR publication remains an application
readiness requirement.

The later [MIME reader slice](evidence/mime-integration.json) qualifies recursive
structure and decoded attachment downloads against the same S3 fixture. Desktop
and 390px browser downloads preserved binary/text/empty-file bytes and Unicode
filenames. Two additional preview messages were imported directly; they created no
SES submissions. Final read-only checks preserved the original seven canonical
hashes and delivery outcomes after the MIME upgrade.

## Useful old-product sources

Paths below are relative to the sibling `kurrier-hosted` repository. Read them as
feature/behavior references, preserving the fresh engine/product boundary.

| Area | Reference | New owner |
| --- | --- | --- |
| Domain identity and verification | `packages/providers/src/mail/ses.ts` (`addDomain`, `verifyDomain`) | Engine provider adapter and management operations; product shows readiness |
| Receipt rules and inbound resources | `packages/hosted-mail/src/receipt-rules.ts`, `src/infrastructure/inbound.ts` | Engine provider integration and durable inbound ingestion |
| Outbound submission | `apps/worker/lib/hosted-mail/sending.ts`, `packages/hosted-mail/src/mail-server/submission.ts` | The existing engine submission kernel with a provider transport |
| Feedback and sending health | `packages/hosted-mail/src/feedback.ts`, `src/feedback/sending-health.ts` | Engine durable provider receipts/status; product surfaces commercial impact |
| Commercial eligibility and quota policy | `packages/hosted-mail/src/entitlements.ts`, `src/sending/quota.ts` | TypeScript product policy with explicit engine-enforced configured limits |
| Object-store operations | `packages/providers/src/store/s3.ts` | Engine storage adapter; Auth/product receive no direct raw-mail authority |
| Remote message mirroring | `apps/worker/lib/jmap/jmap-ingest-email.ts`, `packages/mail-db` consumers | Excluded for engine-backed accounts; no second mutable mailbox store |

The old SES implementation includes infrastructure management, sending, verification
and webhook setup in one provider class. Useful behavior can move in smaller pieces;
copying that class or the old Worker topology is not the transition strategy.

## Isolation and retry boundaries

The old receipt helper discovers and modifies the active SES receipt-rule set.
Only one receipt-rule set can be active at a time, so creating a new bucket alone
does not establish isolation for receiving configuration. Before a selected dev
adapter changes receiving, record the account/region, current active rule set and
resource ownership; preserve unrelated routing. [AWS receipt-rule configuration](https://docs.aws.amazon.com/ses/latest/dg/receiving-email-receipt-rules-console-walkthrough.html).

S3 notifications may repeat and arrive out of order. Inbound work therefore needs
durable event/object identity, acknowledgement after commit, safe replay and a
defined recovery path. Deduplicating a notification must not merge two legitimate
deliveries merely because their message bytes match. [AWS event ordering and duplicates](https://docs.aws.amazon.com/AmazonS3/latest/userguide/notification-how-to-event-types-and-destinations.html).

The engine retains distinct queue acceptance, provider acceptance and recipient
facts. Ambiguous network acceptance becomes uncertain and is not blindly resent;
authenticated feedback can reconcile it later. Definitive provider rejections are
terminal in this dev slice. Current access is checked at the durable attempt claim;
revocation cannot recall already authorized network I/O.

## Remaining rollout work

The selected permanent backend is S3 in the isolated fixture. Source-version pinning,
partial routing, quarantine, retry receipts, cancellation capacity and current-grant
checks have independent regression evidence. These checks do not replace operational
inventory/backfill tooling, quarantine/DLQ administration, broader outage and recovery
drills, retention/cleanup policy or scale measurements. Metadata still includes a
bounded derived body cache; transfers use bounded buffers rather than streaming.

Existing-byte migration/restore, CloudFront's purpose, generic tenant domains and
commercial policy remain separate work. Native IMAP/SMTP/DAV qualification requires
the PostgreSQL protocol ports described in [engine rollout status](engine/rollout-status.md).
Full standard JMAP support remains tracked separately from this provider milestone.
