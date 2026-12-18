# Kurrier integration assessment

Read-only baseline: krokhale/kurrier-hosted main `17521b0445dd5e4875959f3fe4043af641f169c3`. No Kurrier file, service, database or ongoing DAV branch is changed by this prototype.

| Current seam | Source inspected | Future engine boundary |
| --- | --- | --- |
| Hosted mailbox credentials and Worker IMAP | packages/hosted-mail/src/mail-server.ts | Existing internal identity UUID/shared sync secret is not the new public auth model. Use scoped application access and map identities to generic engine mailboxes. |
| User app-password authentication and sharing | packages/hosted-mail/src/mail-server/http.ts; mail-server/passwords.ts; db/init/mail/dovecot/auth/auth.lua | Preserve verified user/workspace/identity grants. Several credential principals can reach one shared identity mailbox. The prototype’s one-owner mailbox is not production parity. |
| Password compatibility | packages/hosted-mail/src/mail-server/passwords.ts | Existing custom scrypt encoding is different from prototype Argon2id. Define compatibility or an approved credential transition; never silently invalidate customers’ passwords. |
| Receipt notification routing | packages/hosted-mail/src/notifications.ts | Current validated SNS/S3 events enqueue normal inbound work. A future delivery adapter needs trusted envelope targeting, durable receipt identity, retry/reconciliation and acknowledgement semantics. |
| Mailbox delivery | packages/hosted-mail/src/delivery/lmtp.ts | Current LMTP delivery targets an identity UUID. Choose a generic engine delivery API/adapter deliberately; do not couple engine persistence to Kurrier tables. |
| SMTP edge authentication | db/init/mail/postfix/main.cf; master.cf; submit.py; mail-server.ts socketmap | Postfix currently depends on Dovecot SASL and Kurrier sender lookup/submission. Removing Dovecot alone breaks that integration. Select direct engine submission or an explicit compatible edge adapter. |
| Outbound SES, billing and feedback | Hosted Mail submission/notification composition; current production path remains unchanged | Local capture does not implement these. Kurrier retains commercial entitlement policy; engine must receive explicit limits/grants and persist uncertain submission outcomes before any live adapter. |
| Web/index synchronization | Existing Mail database and Worker composition | Define an authoritative mailbox/change API and a resumable downstream feed. Avoid independently mutable Web/IMAP copies; reconcile flags, deletions and indexes deliberately. |

## Planned application contract

The independent service owns generic principals, mailbox grants, folder/message state, blobs and delivery/submission records. Kurrier verifies membership/billing and provisions scoped resources through a versioned API; a thin TypeScript client may supply that adapter. Public APIs and shared grants are not implemented by this first local CLI/protocol prototype.

The maintainer revised the DAV direction on 18 December 2026: build standalone CalDAV/CardDAV in this engine before Kurrier integration, with a coherent principal/credential/grant model for shared resources. See [business context and DAV requirements](dav-direction.md). This supersedes the earlier plan to keep DAV exclusively in Kurrier. Existing Baikal services and any current Kurrier DAV work stay unchanged until separately verified integration/migration; their in-progress code is not claimed as reviewed or tested here. External provider connectors, payments and unrelated Worker jobs remain in TypeScript.

## Migration gates

A future child must inventory Dovecot account/namespace/UID and folder behavior, choose a migration representation, verify original message/attachment bytes and flags, coordinate cutover, reconcile retained provider objects without reviving deleted mail, and demonstrate rollback. No DNS, infrastructure, billing, live mail or customer migration is authorized or performed by this assessment.
