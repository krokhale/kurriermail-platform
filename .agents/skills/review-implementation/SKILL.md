---
name: review-implementation
description: Review Kurriermail diffs or PRs for correctness, mail access, data integrity, durability and regressions. Use for requested reviews; report findings without silently applying fixes.
---

# Review implementation

Follow [root workflow](../../../AGENTS.md#direct-codex-workflow) and affected app
instructions. Review authorizes investigation, not fixes, merge or deployment.
Establish head/base, selected scope and an independent checkout; never switch one
another chat is editing. Root owns role assignments, publication and doc exemptions.

## Understand and verify

Read acceptance, decisions, source, relevant callers and feature docs. Distinguish
implemented capabilities from architecture proposals. Use
[verify-changes](../verify-changes/SKILL.md) for selected checks and evidence reuse.

Review the relevant risks:

- Access: verified Auth delegation, workspace/account grants, aliases, shared-account
  state, revoked sessions/client credentials and management versus mail permissions.
- Persistence/durability: byte integrity, IDs, transactions, concurrent writes,
  retries/checkpoints, replay, orphan handling, schema/history and recovery. Run only
  authorized local migrations; preserve records and never migrate production.
- Mail: consistent JMAP/SMTP/IMAP policy, envelope/MIME integrity, flags, reconnect
  changes and clear queue/provider/delivery outcomes. Do not infer client support
  from a build or a single protocol fixture.
- Architecture: host composition, public package/crate exports, pure versus configured
  modules, SDK contracts, provider capabilities and engine/product ownership.
- Billing: entitlement/quota enforcement, webhook idempotency and preserved agreements.
- UI: [component reuse/defaults](../../../docs/ui.md), real flows, drafts, supported
  locales, empty/error states, accessibility and responsive themes.
- Logging: [safe feature outcomes](../../../docs/logging.md), privacy, no replay,
  outage behavior and accurate coverage claims.
- Documentation: actual behavior and evidence limits, without secrets/customer data.

Do not demand speculative abstractions or unrelated cleanup. A missing static
reference alone does not prove dead code; consider exports and runtime entry points.

## Findings and delivery

Prioritize behavior, acceptance and data safety. Give each finding a concrete
trigger, consequence, file/line and evidence. Separate confirmed defects, suspected
issues, owner decisions and optional improvements; avoid tooling-only style noise.
Do not silently fix findings. Reuse threads and check underlying behavior when
rechecking a fix; focus follow-ups on changes since the reviewed head.

Use the requested surface. Assigned peer review records one durable PR result with
exact reviewed SHA and returns its link. Publish comments/issues only within the
requested workflow; check duplicates, default new triage findings to `needs-review`
and never apply `agent-ready` or reassign without instruction. If no findings are
supported, say so with actual coverage/limits. Merge/deployment remain maintainer-owned.
