# Architecture status

Kurriermail is a fresh paid hosted product. External Gmail/IMAP/SMTP aggregation
is excluded. The old product remains operational and serves as feature/UI guidance.

## Ownership

| Component | Owns |
| --- | --- |
| Independent TypeScript Auth | Identities, credentials, sign-in, federation, OIDC sessions |
| Next.js/product packages | Product sessions, workspaces, membership, invitations, commercial policy, UI |
| `@kurrier/engine` SDK | Server-only signing, management/JMAP transport and capability discovery |
| Rust engine | Canonical mail, accounts, addresses, permissions, change state and protocol enforcement |

Auth uses its own PostgreSQL database. Product data has another database; it contains
no mirrored messages, flags or folders. The hosted engine uses its own PostgreSQL
metadata and message-byte store. Existing SQLite/native protocol implementations
are reference behavior until their PostgreSQL kernel ports are tested. The engine
is imported under `apps/engine`, preserving useful existing modules, with a root
Cargo workspace; crate splitting is driven by actual boundaries.

The hosted engine's body-cache policy omits decoded body values and three derived
body/attachment arrays from new PostgreSQL writes. Canonical MIME stays in the blob
store; requested MIME reads derive those fields from the original bytes. Headers,
preview and attachment presence remain cached for metadata queries. Existing rows
retain older caches until explicitly scoped operator compaction; only two synthetic
qualification accounts have been compacted. See the [body-cache qualification](body-cache-qualification.md).
Logical JSONB reductions do not establish physical disk shrink or hosted-scale
capacity. Blob transfers still use bounded buffers rather than streaming;
broader account reconstruction, indexes, permanent-store migration and byte
cleanup remain separate work.

## Identity and access

Users have stable Auth issuer/subject identities. Workspace-owned mail accounts
survive people leaving. Addresses/aliases route to accounts; explicit user grants
control Read, Modify and per-address Send-as. Shared accounts have shared state.
Workspace ownership does not imply permission to read mail.

The verified product session supplies an actor to server actions/route handlers.
Management and delegated data requests use distinct Ed25519 keys, token types and
audiences. Assertions last 60 seconds; the engine checks current membership/grants.
Management credentials alone do not read mail. Device credentials belong to a
person/device/workspace, separate from mailbox grants.

Workspace removal is agreed to atomically disable engine membership, clear all
grants/Send-as and revoke tenant device credentials. Reactivation restores none of
those rights. Tenant suspension preserves assignments. Product membership changes
and grant requests create a durable typed outbox intent before engine requests;
reconciliation uses stable idempotency keys and records pending failures honestly.
Removal is an immutable outbox barrier. Member generations fence earlier grant/sync
intents; a rejoined user cannot delegate engine data until the current generation
is acknowledged after removal. Monotonic operation ordering also respects retry
backoff, so a rejoin cannot overtake a failed removal.

## Implemented application slice

The web app provides OIDC sign-up/sign-in, hashed opaque product sessions, workspace
creation, members and one-use invitations, mailbox/address administration and
explicit access assignment. Paid eligibility is required for hosted operations;
only named synthetic development workspaces are operator-enabled locally.

Mail reads use delegated JMAP Session, Mailbox/get, Email/query and Email/get.
Read/star/Trash actions use Email/set with an optimistic state check. MIME imports
seed local synthetic messages through actual upload/import. The product stores no
message copies. The SDK discovers the engine's custom preview capability and never
claims complete standard JMAP Mail or submission from a partial implementation.

The SDK also exposes cross-account copy with an explicit stable mutation intent
and optional guarded source cleanup. It retains committed destination IDs separately
from cleanup failure; neither transport uncertainty nor restoring permissions
silently starts a new copy/deletion. Canonical bytes are reused, target identities
and threading are account-local, and current engine grants apply on replay. The
[isolated copy evidence](evidence/copy-integration.json) includes actual S3 reads,
partial outcomes, replay and cleanup denials. There is no copy/move UI in this slice.

Read-only `Email/parse` interprets raw message blobs, uploader-private temporary
blobs and explicit nested attachments. Its SDK type has null mailbox identity and
never creates an Email to display one. Derived downloads retain the original
source's current Read/ownership/expiry checks. The [parsing evidence](evidence/parse-integration.json)
qualifies nested bytes and state preservation without a new payload store or UI.

Canonical header reads use explicit root or MIME-node projections, with typed
SDK helpers for ordered raw fields and seven parsed forms. The
[header evidence](evidence/header-integration.json) covers real SDK/S3 behavior,
source permissions, unchanged summaries/bytes/state and prior SES preservation.
Header-only Get can recover fields without decoding a malformed body; Parse
retains its strict interpretation policy. New raw writes now cache eleven canonical
last-occurrence/NFC header fields, independently of frozen operational facts used
for grouping and accepted intents. Existing rows retain honest legacy provenance
until explicit scoped reconstruction. The selected schema9 upgrade and two-account
reconstruction pass [SDK/S3 qualification](evidence/canonical-cache-integration.json),
including Email-only changes and semantic Date ordering without relabeling threads.
Metadata lists stay PostgreSQL reads. Local reply context exposes only a parent
Email ID; it does not normalize remote namespaces or add permissions. Broader
reconstruction and storage-capacity qualification remain open.

Mailbox lists and conversation navigation request explicit metadata summaries,
keeping object reads out of those batches. Selected MIME structure and leaf
attachments are derived from canonical bytes on demand, including older messages;
no part table or second payload store is introduced. Downloads use the authenticated
server broker and recheck engine Read plus the live Email/blob association after
I/O/decoding. Known malformed encodings preserve raw recovery and show a newly
authorized summary instead of hiding navigation. MIME reads remain bounded to 16MiB
aggregate raw inspection per get and 64KiB decoded body-value previews. These are
preview limits, not complete MIME decomposition or streaming claims. See the
[MIME integration evidence](evidence/mime-integration.json).

Live notifications are small hints through an authenticated server stream. Product
session/membership is checked initially and during the connection; engine grants
are checked independently. Reconnect mints a fresh assertion and refreshes canonical
JMAP data. No event ID is used as a durable mail cursor.

Plain-text drafts and submission use the delegated SDK and canonical engine store.
Save/replacement and queue acceptance have independent stable mutation UUIDs;
uncertain requests retain their prepared intent rather than automatically sending
again. Sent records queue acceptance; bounded status reads separately report actual
internal or SES outcomes. Internal transport accepts active recipient addresses in
the same workspace. The separately bound provider-development tenant uses SES for
all recipients under its dev-domain/simulator allowlist. There is no mirrored mail
store in the application.

Conversations use immutable logical Email/Thread IDs and validated Message-ID,
References and In-Reply-To relationships within a normalized-subject namespace.
Subject-only grouping and message deduplication are excluded. The SDK supports
thread reads/changes, collapse, reply preparation, result references, creation IDs,
bounded filters/header search and query anchors. Late bridges never rewrite existing
thread identities. These are tested preview features, not full JMAP conformance.

## Remaining boundaries

Contacts and Calendar now use delegated `/dav/v1` preview APIs and engine-owned
PostgreSQL collections with immutable RFC vCard/iCalendar blobs. Explicit collection
grants are independent of mail and workspace administration. The web app supports
collection creation, contacts and calendar event editors with ETags, date-only
all-day events with exclusive ends, explicit IANA time zones and simple recurrence.
Complex imported resources remain view-only; unknown fields are retained. Changes
polling refreshes ordinary views and offers a refresh hint while editors are open.
Hosted native DAV protocol adapters, scheduling and DAV push are not implemented.

Dedicated eu-west-1 dev resources and `engine-dev.kurriermail.com` DNS/SES readiness
are verified. Canonical bounded S3 storage is implemented and verified through
actual mail/reply/DAV SDK journeys in a separate fixture. Its async adapter uses
the official credential chain, content integrity checks and a persistent backend
fence; cancellation retains the single object-work capacity lease until blocking
work finishes. Full streaming, scale and existing-store migration are not claimed.
Actual SES submission, receiving and recipient feedback are now qualified in the
isolated provider workspace, including a real browser save/send/read journey.
Durable attempts precede provider I/O; ambiguous acceptance stays uncertain without
blind resend. Authenticated receipt identity/version pins and frozen per-recipient
routing govern inbound replay. The SDK/reader retains positive and negative facts,
distinguishes provider acceptance from recipient SMTP acceptance and supports partial
issues. Observed SES wire references can bind to known sender threads under strict
instance/account/subject constraints; proof arriving after publication does not
retroactively regroup existing mail. The original filesystem/internal preview is
unchanged. See [provider evidence](evidence/provider-integration.json).

General tenant domain provisioning, CloudFront's purpose, external-client hosted
parity, production billing, quotas, customer migration and cutover remain open.
AWS adapters stay outside core; production credentials and existing customer
resources are not reused.

The [provider transition reference](provider-transition.md) maps useful old-product
SES/storage code to new owners and records the qualified isolated journey and
remaining rollout work.
