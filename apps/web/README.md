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
independent Auth suite passed7 cases (including local TLS SMTP); SDK fixtures passed
6 cases including stream framing/bounds; real PostgreSQL product tests exercised
one-use/concurrent invitation handling, tenant/role bounds, owner protection,
two-user grants, durable actor intent, removal and rejoin without restored grants.

The actual local browser completed sign-up/verification/sign-in/OIDC, workspace
creation, Members navigation, shared Support account reading, read/star persistence,
dark theme and390px phone list/reader navigation. Twelve synthetic messages were
uploaded/imported into two real engine accounts. These observations do not prove
SES delivery, hosted native protocol parity, billing, recovery/federation or a
complete JMAP implementation. Live broker, logout and broader forms have separate
follow-up checks; keep the PR draft until required review/evidence is complete.

See [local setup](../../docs/local-development.md), the owning package tests and
[architecture status](../../docs/architecture.md). Contacts and Calendar are newly
selected scope; their actual implemented capabilities will be documented separately.
