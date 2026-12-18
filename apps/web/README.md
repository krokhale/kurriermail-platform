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
HTML rendering/remote images are not implemented. Lists show the newest50 messages;
full search, grouped threads, attachment-part download, pagination UI and compose/
submission remain unfinished. Trash does not permanently delete mail; restore UI
is follow-up work. No account password is shared between users.

## Verification checkpoint

Application builds and focused checks run against the pinned dependencies. The
independent Auth suite passed8 cases (including local TLS SMTP and exact registered
logout confirmation policy); SDK fixtures passed
8 cases including stream framing/bounds and conditional DAV transport; real PostgreSQL product tests exercised
one-use/concurrent invitation handling, tenant/role bounds, owner protection,
two-user grants, durable actor intent, removal and rejoin without restored grants.
The queued-outage regression covers a delayed old grant, delayed removal and rejoin
before recovery: the removal barrier persists, old intents are superseded, web
delegation waits for the acknowledged membership generation, and the old device
credential remains permanently revoked while the peer retains access.

The actual local browser completed sign-up/verification/sign-in/OIDC, workspace
creation, Members navigation, shared Support account reading, read/star persistence,
dark theme and390px phone list/reader navigation. A separate SDK mutation updated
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
