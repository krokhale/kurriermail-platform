# Kurriermail engineering instructions

## Scope

This is the fresh Kurriermail monorepo: a paid hosted mail product. The sibling
`kurrier-hosted` repository is a feature and UI reference, not an implementation
to copy wholesale. External IMAP/SMTP account aggregation is out of scope.
Reuse the existing independent TypeScript Auth service when its import is selected.

Follow applicable app/package instructions. Explicit maintainer instructions take
precedence. Discussion-only requests authorize no file changes. Work only in the
selected repository and scope; reading sibling repositories does not authorize edits.
Current implementation is authoritative; distinguish implemented behavior from plans.
The repository now includes web/Auth applications and product/SDK packages. Read
the owning documentation for implemented capabilities and remaining preview limits.

## Simplicity

- Inspect existing code, callers, schemas and public exports before changing them.
  Reuse implementations and dependencies; prefer the smallest coherent solution.
- Avoid speculative abstractions, duplicate logic, runtime feature registries and
  unrelated refactors. Apply requested changes directly; use Git for comparison
  and rollback rather than adding preview switches or restore controls.
- Use clear URL hierarchies with path segments for application navigation, search,
  filters, tabs and pagination. Preserve protocol-defined query parameters and
  Auth callbacks; do not rewrite standards to satisfy an application URL convention.
- Keep server actions in one file per feature under `lib/actions`; ordinary helpers
  belong in descriptive `lib/helpers/<feature>/` folders. Split files for concrete
  ownership, loading or runtime boundaries, not for a file-count target.
- Preserve type safety. Validate untrusted structured data at boundaries and infer
  types from schemas rather than maintaining parallel definitions. Handle failures
  explicitly and preserve useful, private diagnostics without exposing secrets.

## Architecture and ownership

See [architecture status](docs/architecture.md) for agreed direction and open decisions.
Apps own routes, configuration, runtime composition and deployment. Feature packages
own business workflows, schemas, actions and tests. Use declared workspace
dependencies and intentional public exports; never import another app's private source.
Keep client-safe modules, pure definitions and configured server code separate.

- TypeScript Auth owns identity, sessions and federation in an independent store.
  An authenticated identity alone grants no workspace or mailbox access.
- Kurriermail owns workspaces, invitations, billing, plans and product administration.
- The Rust engine owns canonical mail data, mail operations, protocol enforcement
  and durable mail processing. Do not recreate a mirrored application mail store.
- The server-only TypeScript SDK exposes user-scoped JMAP and privileged management
  operations under contracts agreed with the engine lead. Discover capabilities;
  the mail preview is not a claim of complete standard JMAP or Internet submission.
- Rust is supported under `apps/engine` with a root Cargo workspace. Preserve useful
  imported modules; split crates only for concrete boundaries. pnpm independently
  manages JavaScript/TypeScript workspaces. Product and engine stores remain separate.
- Keep provider/storage implementations outside engine domain logic behind agreed
  interfaces. Do not add adapters or abstractions for hypothetical requirements.

Explain affected components, compatibility and migration before changing a material
boundary. Preserve independently deployable services and their explicit contracts.

## Security, mail and durable processing

- Enforce workspace, user, account and resource relationships on server and persistence
  paths. A resource ID, UI filter, email address or asserted user ID grants no access.
  Workspace administration must not silently grant permission to read messages.
- Engine APIs and SMTP/IMAP must enforce the same account grants and revocation
  policy. Keep privileged management credentials server-side; design verified
  Auth-to-engine delegation before implementing it.
- Protect passwords, tokens, signing keys, credentials, private URLs, connection
  strings, message content and customer data. Use private environment/secret storage;
  never put secrets in Git, command arguments, build layers, logs or screenshots.
- Preserve message bytes, identifiers, flags and shared-account state. Define retry,
  idempotency, concurrency, checkpoint and partial-failure behavior explicitly.
  Queue acceptance, provider acceptance and recipient delivery are distinct outcomes.
- Reconcile durable state after reconnect; notifications are hints, not the only
  record of a change. Reliable asynchronous work needs an explicit owner.
- Use synthetic accounts/messages and isolated services for tests. Do not send real
  mail/invitations to customers or exercise live payment resources without authorization.
- Keep paid entitlement and quota policy explicit. Preserve billing agreements,
  webhook idempotency and currency handling. Commercial decisions remain maintainer-owned.

## Data and migrations

Inspect models, relationships, constraints and query patterns first. Discuss needed
schema names, fields, enums and relationships; record agreed designs in the issue
before implementation. Keep one owning schema entry per app/package, with app-owned
assembly and migration history. TypeScript JSON/JSONB boundaries use Zod-derived
types; Rust boundaries use typed validation and the agreed protocol contract.

For hand-authored SQL use zero-padded numeric prefixes and short descriptions;
preserve an imported service's established migration chain and tool conventions.
Never rename or edit applied migrations. Verify constraints, transactions,
concurrency, tenant isolation, existing-data compatibility and rollback limits.
Approved local-development migrations need no extra confirmation; preserve records.
Resets, destructive operations and production migrations require explicit authorization.

## Components, forms and actions

Read [UI conventions](docs/ui.md) before UI work. Inspect existing components and
comparable screens; prefer reuse, composition and supported variants. Keep generic
UI behind the project's facade, with Beta Lab dependencies pinned when adopted.
Old Kurrier UI guides product behavior; it does not impose its implementation.

Prefer Server Component reads above small client interaction leaves. Use feature
server actions for mutations and API routes for necessary HTTP/protocol boundaries.
When introduced, reuse `ReusableForm`, `ReusableFormButton`, `decode`, `handleAction`
and `FormState`; inspect actual exports first. Decoder field options replace manual
ordinary-field reparsing, while preserving binary upload handling. Authenticate,
validate and derive ownership on the server; retain drafts on failure and refresh
affected views after success.

Shared components/theme tokens own repeated sizing, colors, spacing and validation
appearance. Local styling serves required layout/accessibility or approved design.
Keep semantic HTML/Tailwind presentation separate from interactive controls. Use the
route's agreed UI stack; choose the initial stack before importing either reference
project's dependencies. Install official shadcn components through its configured
CLI when applicable. Do not add another component library to obtain a cosmetic variant.

## Localization

Preserve the supported locale inventory once selected; this setup does not inherit
BCDF's en/hi/mr inventory or the old product's locale count. Use server-loaded typed
dictionaries and pass only needed sections to clients. Include validation, empty
states, accessibility and feedback. Keep keys/placeholders consistent and language,
timezone, country and billing currency independent. Do not translate technical IDs
or customer-authored mail. See [maintain-localization](.agents/skills/maintain-localization/SKILL.md).

## Operational logging

Follow [logging conventions](docs/logging.md) and
[add-feature-logging](.agents/skills/add-feature-logging/SKILL.md), adapted from the
newer BCDF integration. Feature owners define typed safe outcomes; hosts own runtime
identity, release, credentials and delivery. Use the released Beta Lab SDK for Node
operations rather than copying timing/context/transport machinery. Rust integration
must be agreed with the engine lead; do not assume a Node SDK runs in Rust.
Telemetry is best effort and must not change business outcomes, replay writes or
substitute for durable mail state, billing records or audit history.

## GitHub planning

GitHub Issues is the development tracker once a remote is configured. Until then,
the approved chat scope governs local bootstrap work; do not invent issues or PRs.
Use native parents/sub-issues, dependencies, statuses, assignments and existing views.
Check duplicates and preserve history. Priority is optional; leave Effort unset for
new work. Do not add deadlines, sprints, story points or artificial epic labels.

Use only `bug`, `enhancement`, `documentation`, `needs-review` and `agent-ready`.
`needs-review` means backlog discussion, not PR review. Apply `agent-ready` only on
explicit instruction after written scope approval; labels never dispatch work.
Normal progress is Todo → In progress → In review → Done. Keep issues In review
while a PR is open; closing/completion follows maintainer merge and resolved scope.

Record schema decisions and important acceptance criteria in the issue. For approved
visuals, link or embed the canonical artifact. Visual UI PRs need synthetic screenshots
of the implementation published on the PR; mocks alone do not verify functionality.
Keep review images out of Git and verify that published evidence renders.

## Direct Codex workflow

The maintainer selects work and architecture. Approved implementation covers the
issue, branch, checks, commits, PR, assigned peer review and readiness. Planning
alone does not begin implementation. No automated dispatch, scheduled workers,
automatic review cycles or routine cross-chat broadcasts are enabled by this repo.
Use assigned roles/pairs; do not invent recipients or spawn agents without authorization.
Keep chat IDs, checkouts, ports, VMs and assignments in machine-local records outside Git.

- Confirm repository, branch, machine and staged/unstaged/untracked state. One chat
  edits a checkout at a time. Preserve others' work; never stash, reset, discard or
  commit it. No force push, destructive Git or history rewrite without authorization.
- VM work uses explicit `orb -m <assigned-vm>` with verified hostname, Linux OS and
  resolved path. A Mac-mounted path is not VM execution. Use assigned services,
  ports, caches and isolated test data. Native previews use their own Mac checkout.
- Start selected implementation on a focused `codex/` branch from current main;
  commit only task files. Integrate newer main when relevant and recheck affected inputs.
- Agent-authored GitHub writes use the `betalab-worker` App once repository access
  is configured. Prefer suitable connector operations that preserve App identity,
  otherwise established App tools/API. No personal-auth write fallback; keep secrets
  private. The authorized remote is `krokhale/kurriermail-platform`.
- For assigned peer/native-helper exchanges, send an actual tool-delivered request
  and verify acceptance. Give helpers one action, artifact path, destination and caption.
  Do not poll chats or relay acknowledgements routinely. This does not authorize
  unrelated external messages.
- Keep one durable PR report with scope, checks, evidence and limits. Send the assigned
  reviewer the PR, exact head/base and brief delta after author checks. Peer review
  uses an independent same-project chat/checkout and records its reviewed SHA on the
  PR. Fix the same branch and request focused rechecks for changed inputs.
- Documentation/instructions-only PRs need author self-review and relevant doc checks,
  not peer review. Reviewers do not edit implementations or authorize merge.
- Complete [final readiness checks](.agents/skills/verify-changes/SKILL.md#final-pr-readiness-check),
  verify required final-head review/screenshots, mark Ready and read back head plus
  `draft: false`. Missing requirements stay recorded on the draft PR. Report directly
  to the maintainer. Use `Closes` for complete scope and `Refs` for partial scope.
- Merge only with explicit maintainer authorization; never enable auto-merge. The
  maintainer has authorized agents to commit, create PRs and merge qualified changes
  until that authorization is withdrawn. Preserve checks, assigned peer review and
  exact-head readiness before each merge. UI work and screenshot publication are
  deferred for the current platform/SDK architecture phase; record that deferral
  rather than claiming visual qualification. Production deployments, configuration
  and infrastructure changes still require selected scope. Use dedicated Kurriermail
  resources rather than repurposing another product's stores or credentials.

## Verification and reporting

Select tool output for the current question and expand when needed for correctness.
Keep useful failures, warnings and limits visible without dumping private logs.
Reuse evidence only while source, dependencies, fixtures, configuration and environment
inputs remain unchanged. A build/type check is not a browser or protocol-client check.

Use pnpm for TypeScript and Cargo for Rust after their owning manifests exist.
Inspect actual scripts/targets before running checks; never invent a passing test
placeholder. Rust changes normally need scoped formatting, Clippy and tests using
the selected toolchain/features; protocol/durability changes need behavior evidence.
Tests belong with the owning app/package/crate; docs belong in its `docs/` with a
README entry point. Prefer meaningful journeys and critical access/data-integrity
tests over implementation-mirroring tests or new test infrastructure.

For instructions-only work check links/anchors, skill metadata, referenced commands,
new files, intended diff and whitespace; skip unrelated builds and services.
Use [verify-changes](.agents/skills/verify-changes/SKILL.md) for implementation.
Report what changed, checks actually run, baseline failures/skips, risks, unresolved
decisions and actual commit/push/deployment state. Keep detailed evidence in one PR
report or selected artifact and chat updates brief. Never claim unrun checks passed.

## Repository skills

- [next-dev-loop](.agents/skills/next-dev-loop/SKILL.md): running Next.js and browser verification.
- [next-bundle-optimizer](.agents/skills/next-bundle-optimizer/SKILL.md): bundle investigation; audit by default.
- [frontend-design](.agents/skills/frontend-design/SKILL.md): deliberate UI design within project conventions.
- [web-design-guidelines](.agents/skills/web-design-guidelines/SKILL.md): UI/accessibility review.
- [setup-github-workflow](.agents/skills/setup-github-workflow/SKILL.md): native GitHub planning.
- [resolve-github-issues](.agents/skills/resolve-github-issues/SKILL.md): selected implementation through PR readiness.
- [add-feature-logging](.agents/skills/add-feature-logging/SKILL.md): safe feature-owned operational events.
- [verify-changes](.agents/skills/verify-changes/SKILL.md): proportional TypeScript/Rust verification.
- [review-implementation](.agents/skills/review-implementation/SKILL.md): independent review and findings.
- [maintain-localization](.agents/skills/maintain-localization/SKILL.md): locale consistency and translations.
- [release](.agents/skills/release/SKILL.md): readiness and maintainer handoff.

### Next.js agent tooling

Before changing Next.js behavior, read the affected installed version's bundled
`node_modules/next/dist/docs/` and preserve generated app instructions. The copied
`.codex/config.toml` configures Next devtools through pnpm when the environment is
ready; it does not install dependencies or start a server. Confirm assigned path,
port and `get_project_metadata` before diagnostics; never inspect another chat's
server through automatic discovery. Mac and VM localhost are different environments.

Use the browser tools permitted by the current harness. This overrides the vendored
dev-loop skill's `agent-browser` CLI requirement; do not globally install a browser
tool as a workaround. Keep framework and browser verification; report unavailable
React introspection or other diagnostics as limits. Do not upgrade frameworks just
to satisfy a skill without selected upgrade scope. Preserve `.next` while dev runs;
use separate ports/output for production checks. Upstream sources/licenses are
recorded with vendored skills; refresh them deliberately, not on every task.
