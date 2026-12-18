# Provider transition reference

The local hosted preview uses filesystem blobs and internal delivery. No AWS or
DNS resource has been created or changed for this integration. This inventory
guides the next selected provider slice; it does not define an implemented API.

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

The engine should retain distinct queue acceptance, provider acceptance and final
delivery/feedback states. A transport timeout needs an explicit uncertainty policy;
it must not turn into an unconditional resend. Internal transport evidence does
not qualify a future SES implementation.

## Next complete acceptance journey

Use separately named dev resources and synthetic verified participants. Prove
domain ownership/readiness, create and assign an address, ingest provider-received
bytes into canonical engine storage, read them through the web SDK, enqueue an
authorized send and reconcile provider status. Repeat inbound notifications and
restart workers to check for duplicate deliveries. Exercise shared-user revocation
and preserve the other member's access.

Permanent object-store selection, existing-byte migration/restore and CloudFront's
purpose remain explicit decisions. Native IMAP/SMTP/DAV qualification additionally
requires the PostgreSQL protocol ports described in
[engine rollout status](engine/rollout-status.md).
