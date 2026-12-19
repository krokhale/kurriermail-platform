---
name: resolve-github-issues
description: Implement maintainer-selected Kurriermail issues through checks, a reviewable PR and assigned review while preserving app, package and engine ownership. Does not merge or deploy.
---

# Resolve GitHub issues

Use [root workflow](../../../AGENTS.md#direct-codex-workflow), applicable app
instructions and the selected issue's scope. The authorized remote is
`krokhale/kurriermail-platform`; use the configured `betalab-worker` App and inspect
actual issue/PR state rather than inventing publication or completion.

Read latest issue comments, acceptance, decisions, dependencies and existing PRs.
Verify paths and behavior against current source. Resolve material product,
architecture, schema, billing or engine-ownership uncertainty before affected edits;
continue independent authorized work. Record agreed decisions in the issue.

Reuse existing actions, schemas, components, adapters and public exports. Preserve
locale inventory, Auth/product/engine boundaries and data/permission invariants.
Use actual pnpm/Cargo tooling in the assigned environment; do not scaffold engine
structure or import services merely because the roadmap mentions them.

Remove confirmed obsolete code/tests only in the touched scope while retaining or
migrating useful coverage. Inspect public consumers, dynamic/framework entry points
and test discovery before declaring code unused. Never remove failing tests to
manufacture success; broader cleanup is separate work.

Use [verify-changes](../verify-changes/SKILL.md) and relevant logging/localization
skills. Review the whole intended-base diff and new files for acceptance, access,
retries, partial failure, docs and secrets. Use synthetic data; real customer mail,
live payments and production operations need selected authorization.

Publish through root's App identity and assigned peer workflow once access exists.
Keep one PR report, address feedback on the same branch and request focused rechecks.
Complete [final readiness](../verify-changes/SKILL.md#final-pr-readiness-check),
preserve issue history/partial progress and report actual delivery state directly
to the maintainer. Only the maintainer merges/deploys.
