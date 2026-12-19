# First application integration

Approved in the Kurriermail lead chat: work autonomously with the assigned engine
lead on a fresh product for sign-up/sign-in, hosted mail and members. Use old
Kurrier for feature/UI guidance, BCDF for implementation conventions, and reuse
the independent Auth service. Local commits/PR preparation and dedicated labelled
AWS dev resources are authorized. No production deployment or main merge.

## Ownership and checkpoints

- Application lead: web/Auth, product persistence, UI/i18n/logging and TS SDK.
- Engine lead: isolated engine checkout, `apps/engine`, root Cargo files and
  `docs/engine`. PostgreSQL chosen for fresh hosted metadata; existing SQLite
  protocols are reference behavior until ported and tested.
- Bootstrap baseline is `bcb01fb`; application work is on `codex/web-auth-foundation`.
  Engine work is on its own local clone/branch. Integrate reviewed commits without
  switching or editing another lead's checkout.
- GitHub is `krokhale/kurriermail-platform`, with the authorized `betalab-worker`
  App. Application issue#1 and engine issue#2 track the foundation; engine PR#3
  remains draft. No main merge or production deployment.

## Sequence

1. Establish current compatible web stack and BCDF-style package boundaries.
2. Import independent Auth/migration history; adapt only the necessary shared
   presentation and transport-validation dependencies. Keep its independent database.
3. Agree typed engine management/delegation/JMAP contracts and implement a server-only SDK.
4. Add product identity links, web sessions, workspace membership/invitations and
   durable engine-operation reconciliation. Mail accounts/state remain engine-owned.
5. Build the familiar workspace sidebar with Mail, Kurrier Mail administration
   and Members. Use English initially with server-loaded dictionaries/root language
   params; Auth retains its existing supported locale inventory. Additional web
   translations are not fabricated by this first slice.
6. Integrate real engine flows, shared-account grants, receive/read/send/reconnect
   and connected-client revocation. Unsupported capabilities stay visibly unavailable.
7. Verify with synthetic isolated accounts/messages, record evidence and prepare PRs.

## Product persistence design

Agreed and implemented application-owned tables for this selected scope:

- `users`: UUID, verified Auth issuer+subject unique, display name/email, timestamps.
  Identity is issuer+subject, never email matching.
- `web_sessions`: hashed opaque token, user FK, expiry/creation, optional Auth session
  reference. No raw session token or provider credential stored in ordinary records.
- `workspaces`: UUID, name, subscription eligibility state, timestamps. Development
  eligibility is operator-seeded; no free sending or invented live billing agreement.
- `workspace_members`: workspace/user unique, owner/admin/member role and active
  membership. Product administration alone grants no message access.
- `workspace_invitations`: workspace, intended address, role, hashed one-use token,
  inviter, expiry and accepted/revoked status. Acceptance requires verified matching
  identity, transactionally establishes membership and queues engine reconciliation.
- `engine_operations`: UUID, workspace, typed operation intent, idempotency key,
  pending/succeeded/failed/superseded state, attempts/next attempt/result reference.
  Never store passwords or private signing keys in operation payloads.

Migration001 establishes these product relationships; migration002 adds the
requesting actor to engine operations. Migration003 adds membership generations,
engine acknowledgements and monotonic outbox ordering for immutable removal barriers.
Applied history is immutable. No mail/flag/folder
mirror tables. Engine principals/tenants use stable application UUID external keys.
Explicit grants and account/address records are canonical in the engine. Membership
revocation must durably disable engine membership as well as application access;
report pending reconciliation honestly during an outage.

## Dependency decisions

Registry verified 18 December 2026: Next16.5.3, React19.3.1, Mantine9.9.1,
Better Auth/provider/adapter1.7.30, TypeScript7.1.2, stable Drizzle0.45.4,
pnpm12.30.1. Node24.22.2 follows the BCDF runtime pin. Exact versions are recorded
in manifests/lockfile. Beta Lab UI/logging retain released independent pins.
The shared Mantine9.9.1 override prevents two incompatible provider contexts when
using Beta Lab UI's earlier dependency pin; verify actual forms/provider rendering.
Current pnpm reads overrides from workspace YAML, not the package.json `pnpm` field.

## Verification checklist

- Installed versions/peer compatibility and credential-free web build.
- Independent Auth compile, existing safe config/presentation/SMTP tests and real
  isolated signup/login/OIDC session flow; do not claim original repo evidence as new.
- SDK signature/key-purpose separation, current permissions, idempotent retry and
  secret-free failures against the actual engine plus focused protocol fixtures.
- Product membership/invitation scope, session expiry, grants and revocation, with
  partial-failure/retry coverage in isolated PostgreSQL.
- Real browser interactions, phone/desktop layouts, theme/forms/accessibility and
  screenshot evidence; external-client evidence remains distinct.
- Final diff, source provenance, published PR/review state and remaining limits.

## Expanded scope

The maintainer additionally authorized Contacts and Calendar on18 December2026.
Coordinate real engine-owned collections, grants, stable IDs and API/DAV behavior;
reuse the product identity/workspace boundary. Do not create a competing TS store
or claim hosted DAV support from the imported SQLite reference implementation.
