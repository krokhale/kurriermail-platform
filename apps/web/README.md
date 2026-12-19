# Kurriermail web

Next.js16.5.3 / React19.3.1 application using the project UI facade, shadcn layout,
Mantine controls and released Beta Lab form/logging conventions. Server dictionaries
and language root params follow BCDF; English is the initial web inventory. Auth
retains its existing independent locale inventory.

## Working slice

- OIDC PKCE/state/nonce, verified issuer/subject and email; opaque hashed product
  sessions, workspace membership and paid eligibility checked server-side.
- Workspaces, members, role bounds and intended-recipient one-use invitations.
- Durable typed engine-operation intents with current-state reconciliation, explicit
  grant actor records, safe retries and visible pending failures.
- Mailbox/address management with explicit Read/Modify/Send-as assignments.
- Real engine-backed mailbox lists, message summaries, plain-text reading, read/star
  changes, Trash moves and capability-discovered update hints.
- Desktop panes and phone list/reader navigation, dark/light themes, dictionaries
  for product feedback/accessibility, safe telemetry without mail/user content.

Mail data is canonical in the engine. HTML-only messages use the preview fallback;
HTML rendering/remote images are not implemented. Lists show the newest 50 rows,
with conversation grouping when discovered. Full body search and pagination UI
remain unfinished. Authorized attachment downloads are available in the reader.
Conversation collapse, thread reading, reply/reply-all and bounded header filters
are available through the capability-discovered SDK. Trash does not permanently
delete mail; Restore to Inbox is available from its reading pane. No account password is shared between users.

## Verification checkpoint

Application builds and focused checks run against the pinned dependencies. The
independent Auth suite passed8 cases (including local TLS SMTP and exact registered
logout confirmation policy); the foundation SDK fixtures covered stream framing,
bounds, conditional DAV transport and submission failure/uncertainty mapping; real PostgreSQL product tests exercised
one-use/concurrent invitation handling, tenant/role bounds, owner protection,
two-user grants, durable actor intent, removal and rejoin without restored grants.
The queued-outage regression covers a delayed old grant, delayed removal and rejoin
before recovery: the removal barrier persists, old intents are superseded, web
delegation waits for the acknowledged membership generation, and the old device
credential remains permanently revoked while the peer retains access.

The actual local browser completed sign-up/verification/sign-in/OIDC, workspace
creation, Members navigation, shared Support account reading, read/star persistence,
dark theme and 390px phone list/reader navigation. A separate SDK mutation updated
the open browser reader through the authenticated live broker without navigation
or manual refresh. Synthetic Bob completed intended-recipient invitation acceptance,
initially saw no mailbox from membership alone, and completed OP logout back to
the product home. Twelve synthetic messages were
uploaded/imported into two real engine accounts. These observations do not prove
SES delivery, hosted native protocol parity, billing, recovery/federation or a
complete JMAP implementation. Keep the PR draft until final-head peer review and
published visual evidence are complete.

See [local setup](../../docs/local-development.md), the owning package tests and
[architecture status](../../docs/architecture.md). Contacts and Calendar are described below.

## Contacts and Calendar preview

Real delegated engine APIs back collection creation, contact list/detail/create/edit,
calendar month/phone agenda and conditional event create/edit/delete. All-day dates
have exclusive ends; timed events use an explicit IANA timezone. Simple recurrence
can be edited as a complete series. Complex imported resources remain view-only.

Contact edits send only changed properties. Unchanged grouped email/phone fields
and unknown TYPE/custom metadata are retained; unsupported replacements reject
rather than flattening them. Collection state polling uses the current product
session and grants, and offers a refresh hint while an editor is open to preserve
drafts. There is no separate product contacts/calendar database.

Actual browser checks passed contact create/edit and persistence after reload,
timed event create/edit, all-day exclusive-end creation, recurrence rendering and
phone agenda and contact reader/back navigation. A real SDK/PostgreSQL test passed exact raw vCard import, custom
labels/grouped properties surviving a note-only edit, stale ETag rejection, separate
collection grants/read-only denial, tombstones, all-day range projection and
removal/rejoin without restored collection access. Permanent-delete UI confirmation
was not clicked in the browser; disposable test records were deleted through the
SDK. Native hosted DAV, invitations/RSVP, scheduling, photos/groups editing and
advanced recurrence editing remain outside the preview. Views currently scan the
first100 resources and show a notice if more are available.

## Drafts and internal delivery

The server-only SDK now exposes current sending identities, immutable draft
creation/replacement, submission and bounded live job-status reads. The web editor
uses Save draft, then Send saved draft. Unsaved changes disable sending; an uncertain
response retains the original request and mutation UUID for an explicit retry.
Queue acceptance moves the saved attempt into Sent; the status screen separately
reports queued, delivered within the workspace, or failed. Polling never sends mail.

Only active addresses in the sender's workspace can receive this preview. There is
no Internet delivery claim. The editor is plain text, with To/Cc/Bcc and an explicit
authorized From identity. HTML/attachment drafts remain view-only in this editor;
the SDK can upload octet-stream attachments separately for supported engine drafts.

The real SDK integration test passes Send-as denial, save/replay, conditional
replacement, old-ID removal, submission replay, terminal internal delivery,
exactly one To+Bcc recipient copy, stripped recipient Bcc and rejected external
recipients preserving Drafts. The browser first confirmed disabled Compose and
route denial without Send-as. After the maintainer-approved local Support grant,
Bob completed desktop draft creation, replacement navigation, reload persistence,
Unicode body/Bcc retention and sending. Unsaved changes disabled Send. Sent and the
recipient Support Inbox each retained exactly one copy after reload; Drafts was
empty after sending.

At 390px, sending a saved draft without recipients showed the expected rejection
and retained editable fields. Adding a recipient and saving a replacement recovered
successfully. The phone status screen visibly changed from Queued to Delivered
through automatic polling, without manual refresh. Both journeys exercised
application source `fdc06ea` against reviewed engine `eeffa62`; no runtime source
change was needed. Current Next diagnostics report no compilation, configuration
or session errors. Synthetic screenshots remain outside Git; publishing them on
the PR is still a readiness requirement.

## Provider delivery status integration

The delivery reader accepts the agreed internal/SES status union and renders
provider acceptance separately from recipient SMTP acceptance. Recipient facts
retain positive and negative outcomes together, including pending recipients in a
partially failed submission. Reads are bounded to thirty polls with a request
deadline; uncertain acceptance never causes a send. Revoked access reloads through
the authenticated page. The browser DTO omits opaque provider identifiers.

Compose is available when discovered draft support and either internal or external
submission are present, subject to current engine Send-as rights. The isolated
development provider scope permits only its test domain and approved simulators.
The original preview remains on its internal engine; a separate development
workspace now uses the qualified S3/SES fixture. Actual cloud checks covered a
Support-to-Alice/Bcc roundtrip and reply, accepted simulator delivery, bounce and
complaint facts, preserved canonical bytes and conversation identity after the
bounded SES wire-reference correction. They used six deliberate intents, retaining
the original four records that exposed the first threading gap.

The browser used the independent Auth flow, saved and reloaded a Unicode draft,
sent it once through SES, observed terminal delivery, read the two-message Sent/Inbox
conversation and confirmed Drafts was empty. This seventh intent completed before
the first status observation; no new queued-to-delivered visual transition is claimed.
Desktop and 390px phone status views separately showed delivered, bounce and
acceptance plus complaint. Final read-only SDK checks preserved all seven canonical
hashes after the engine precision update. No customer mail was used.

The final SDK boundary has 23 focused tests, package/application type checks and a
48-route Webpack production build. The default Turbopack build hit the local
sandbox's child-process IPC bind restriction; the compiler configuration was not
changed. Source review, real-provider evidence and visual qualification are distinct.
Screenshots remain outside Git and still need publication on the draft application
PR. See [provider transition](../../docs/provider-transition.md) and the
[revisioned evidence](../../docs/evidence/provider-integration.json) for scope and
remaining operational, native-client and standard-JMAP gates.

## MIME structure and attachments

The MIME slice uses explicit metadata-only list/conversation reads and an
attachment section in the selected-message reader. Each download goes through a
server route that verifies the product session/eligibility and delegates current
engine Read access; mailbox IDs and part IDs alone grant no authority. Downloads
retain attachment disposition and no-store/nosniff headers. Filenames are treated
as bounded Unicode basenames, never paths. There is no public object URL or inline
attachment rendering.

A malformed/oversized body keeps a freshly authorized summary and list navigation,
with explicit body-unavailable feedback. Authorization/storage failures do not use
this fallback. No empty body or attachment fields are invented for summary reads.

27 SDK fixtures, three focused read/filename tests, package/application TypeScript
and a separate Webpack build pass. The real SDK/S3 journey passed canonical-byte
integrity, recursive MIME structure, decoded parts, Unicode names, opaque attached
messages, normalized text versus exact CRLF octets, malformed-body summary/raw
recovery, shared Read/revocation and stale links after deletion. `pnpm test:mime`
uses the isolated test environment and imports synthetic MIME only; it never sends.

The genuine browser session downloaded binary, UTF-8 text and genuine zero-byte
attachments through the app broker; expected hashes and Unicode filenames matched.
At 390px, the reader fit without horizontal overflow, keyboard activation downloaded
the same bytes, and Back/list/unreadable-message navigation worked. Light theme was
exercised; no new dark-theme run is claimed. Default viewport was restored. An
anonymous broker request returned 403 with no bytes. All seven prior SES submissions
retained their canonical hashes/statuses after this update, without resending.
See [MIME evidence](../../docs/evidence/mime-integration.json). Captured screenshots
remain outside Git and still need PR publication. The maintainer subsequently
deferred UI work/publication for the platform phase, and the qualified stack was
merged through [PR20](https://github.com/krokhale/kurriermail-platform/pull/20).

## Body-cache compatibility

The [phased SDK qualification](../../docs/body-cache-qualification.md) freezes
synthetic message reads and byte hashes before an engine storage-policy upgrade,
then compares them after operator-scoped metadata compaction. It adds no product
or SDK maintenance endpoint and never submits mail. Matching engine implementation,
independent review and the actual after-compaction phase have passed against the
reviewed development candidate. [Evidence](../../docs/evidence/body-cache-integration.json)
records unchanged API/state/byte output and seven prior provider jobs with no sends.
