---
name: verify-changes
description: Verify Kurriermail changes with relevant TypeScript or Rust checks, behavioral tests, browser or protocol journeys and documentation checks. Use before reporting implementation complete or assessing readiness.
---

# Verify changes

Follow [root policy](../../../AGENTS.md#verification-and-reporting) and affected
app/package instructions. Select checks from changed behavior and risk. The repository contains independently built web/Auth and Rust engine applications.
Inspect their actual manifests and owning tests; do not invent commands or passing results.

## Select checks

Inspect the intended diff, new files, acceptance criteria, manifests, scripts,
toolchain and relevant callers. Identify baseline failures. Reuse reliable evidence
only while source, dependencies, config, fixtures and environment inputs remain
unchanged, recording revision/context. Repeat for changed inputs or uncertainty.

- TypeScript: use pnpm and actual owning type/lint/test/build scripts. Check the
  installed Next.js docs before framework changes. Run only checks that exist;
  a root placeholder test is not evidence. Preserve focused regression coverage.
- Rust: inspect the actual Cargo workspace, toolchain, feature flags and targets.
  Run applicable `cargo fmt --check`, scoped Clippy and tests. Select packages with
  `-p` only after confirming member names; do not force unsupported feature matrices.
  Formatting/build success does not prove SMTP/IMAP interoperability or durability.
- Cross-language contracts: exercise actual SDK-to-engine behavior where affected,
  including permission denials, stable IDs, error mapping and partial failures.
- Data changes: verify migration chain, constraints, transactions, concurrent access,
  retry/idempotency and preserved records with synthetic isolated databases/stores.
- Docs/instructions only: validate local links/anchors, actual referenced commands,
  skill metadata, new files, intended diff and whitespace. Skip unrelated app checks.
- Run `git diff --check` for task changes and inspect untracked/new files too.
  A diff against HEAD alone does not capture someone else's pre-existing work.

Keep feature tests in the owning app/package/crate and documentation in its `docs/`
with a README entry point. Prefer meaningful user/protocol journeys and critical
access/data-integrity checks; avoid tests that merely repeat implementation details.
No new permanent test infrastructure without selected scope.

## Verify behavior

Functional work needs the affected journey, persisted state after refresh/restart,
invalid input and recoverable failure. Authorization changes need direct API/protocol
checks for user/workspace/account scope and revoked grants, not just hidden controls.
Shared accounts must show consistent messages/flags across authorized users.

For mail/durability changes verify relevant byte/MIME integrity, identifiers, flags,
retries, concurrent processing, interrupted writes, replay and recovery. Distinguish
queue acknowledgement, provider acceptance and actual delivery. Cloud-backed storage
and search need evidence for their changed boundaries; do not claim durability or
scale from a unit test. Reconnect clients must reconcile committed change state.

Use synthetic messages/accounts and isolated services. Do not load copied customer
data, contact real recipients, charge live payments or run production migrations.
Apply necessary authorized local migrations without resetting records.

## UI, locales and docs

Follow [UI conventions](../../../docs/ui.md): reuse components/defaults, justify
new variants, keep server/client boundaries and check partial-prop inheritance.
Exercise relevant phone widths, themes, keyboard/focus, navigation, forms and
loading/empty/error states in the actual browser. Use the available harness or
scoped manual checks and state coverage limits. Check supported locale keys,
value shapes and interpolation with [maintain-localization](../maintain-localization/SKILL.md).
The web initially supports English; independent Auth retains its imported locale
inventory. No native/mobile application is assumed.

A browser check does not prove external mail-client compatibility. Record exact
client versions and exercised flows when that is required. Update feature docs
for actual capabilities and limitations; distinguish proposals from implemented
behavior and controlled fixtures from live integrations.

## Report evidence

Use one durable report with revision/context, checks/outcomes, scenarios, reused
evidence, failures/skips, migration state and remaining risks. Do not weaken tests
to make them pass or describe unrun checks as passed. A build is not a browser,
protocol or live-provider journey.

## Final PR readiness check

At task start, make a short checklist from applicable instructions, selected skills,
issue requirements and maintainer decisions. For bootstrap work without an issue,
use approved chat scope. Update it when scope changes.

Before readiness, inspect the actual final diff/new files and published PR against
that checklist. Verify required screenshots/artifacts render at the destination;
local capture alone is not publication. Where root requires peer review, send the
assigned independent same-project reviewer the exact head/base, checklist and
limits, and verify final-head coverage or focused rechecks. Report unmet requirements
on the draft PR unless the maintainer explicitly defers them.

After scoped checks pass, broaden/repeat only for new changes, failures or unresolved
concerns. Preserve others' work and remove only your own temporary artifacts.
