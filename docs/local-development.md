# Local development

This is an isolated loopback development environment, not a public hosted release.
The independent Auth service uses its existing test mode and captures verification
notifications privately; it does not send external mail. Never expose these listeners.

## Setup

Install the pinned Node/pnpm versions and run `pnpm install`. Released private Beta
Lab Git dependencies require an authorized GitHub connection. Do not embed tokens
in Git URLs, lockfiles or command arguments.

From the repository root:

```sh
pnpm dev:setup
pnpm db:up
pnpm db:bootstrap
pnpm build:auth
node --env-file=local/auth-operator.env apps/auth/dist/cli.js migrate
node --env-file=local/auth-operator.env apps/auth/dist/cli.js keys-init
node --env-file=local/auth-operator.env apps/auth/dist/cli.js register-client "$PWD/local/client.json"
pnpm db:migrate
```

Client registration is first-time only and deliberately refuses overwrite. Existing
registrations need an explicit operator migration for configuration changes, rather
than rerunning registration. Setup retains generated private values across runs.
Local configuration, keys, notification captures and development stores are ignored
by Git. They must remain private (directory0700/files0600).

Run these independently:

```sh
pnpm dev:auth
pnpm dev:web
pnpm dev:operations
```

Web uses `http://127.0.0.1:3020`; Auth uses port4120. Product/Auth PostgreSQL uses a
dedicated Docker project on loopback25437, with separate databases and restricted
roles. The engine has its own metadata/storage and listener on loopback21994;
configure it with the public `local/engine-auth.json` only. Its private runtime is
owned separately. Never copy the web's private signing JWKs into engine config.
See the engine's owning documentation after integrating its branch for startup.

## Synthetic walkthrough

Create a synthetic `alice.dev.*@example.invalid` user through normal Auth sign-up,
verify using its private test notification, and sign in via OIDC. Create a workspace
named `Acme Development`. Then:

```sh
pnpm dev:seed
pnpm dev:seed-mail
pnpm dev:seed-pim
```

The guarded seed enables only this synthetic workspace, explicitly assigns its
owner Alice and Support mail accounts, and imports twelve synthetic MIME messages.
The Contacts/Calendar seed creates five fictional contacts and five sample events
through actual delegated APIs, including all-day dates and weekly recurrence.
If the optional synthetic Bob walkthrough fixture exists and Bob has joined, he
creates the collections and Alice receives an explicit collection grant; otherwise
the synthetic workspace owner creates them. Existing seeded resources are preserved.

The operator fixture does not represent payment, free mail eligibility or Internet
sending. Repeated mail seeding uses an ignored local record to avoid duplication.
Do not seed customer mail or real recipient addresses.

Open Mail to read, change read/star state and move messages to Trash. Members
supports invitations as private one-time share links; no invitation email is sent.
Kurrier Mail handles accounts/addresses and explicit access grants. Creating a domain
or entering an address does not imply SES/DNS readiness.

## Verification

```sh
pnpm check
pnpm build:web
pnpm test:auth
pnpm test:engine-client
pnpm test:workspaces
pnpm test:operations
pnpm test:pim
pnpm test:calendar
pnpm test:compose
```

Database tests target the isolated product test database and their own synthetic
engine tenants. Auth SMTP tests use an isolated local TLS fixture. Builds require
no runtime credentials. Web production output uses `.next-production` to preserve
the running development `.next`; `pnpm --filter @kurrier/web start` selects that
same production output. Actual browser checks are recorded separately from builds
and unit/integration tests; no placeholder end-to-end test command is provided.

The compose editor requires an explicit per-address Send-as grant in addition to
Read/Modify. With the named Bob walkthrough fixture present, the guarded
`apps/web/scripts/seed-compose.ts` assigns Support Send-as through the product
operation queue. It requires the named synthetic workspace, active paid development
eligibility and synchronized membership; it is intended for the selected local demo.
This fixture was run after the maintainer explicitly approved that grant. Desktop
and phone browser save/edit/send/recovery checks passed against the actual engine.
Compose's SDK tests use their own isolated synthetic tenants. Only within-workspace
delivery is supported; no SES or external recipient mail is sent.
