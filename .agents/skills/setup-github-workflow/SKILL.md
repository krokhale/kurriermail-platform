---
name: setup-github-workflow
description: Maintain native GitHub issues, dependencies, statuses, optional priority and the five agreed planning labels. Use for backlog triage and organization, not application implementation.
---

# Setup GitHub Workflow

Follow [AGENTS.md](../../../AGENTS.md) for authorization and publication identity.
GitHub is the tracker; the maintainer steers implementation directly in chat.
The remote is `krokhale/kurriermail-platform` and writes use the authorized
`betalab-worker` App. Inspect actual access before
mutations; this skill does not create a remote unless selected. It does not start
implementation, services, reviewers or automated dispatch.

## Inspect and preserve

Confirm the repository and authenticated account without exposing credentials.
Read the relevant issues, comments, native parent/sub-issue relationships,
dependencies, fields, statuses, assignments and linked PRs. Check duplicates before
creating issues and reuse existing views. Prefer the GitHub connector; use documented
CLI/API capabilities or the native UI for unsupported operations. Do not invent
API flags, endpoints or parallel tracking infrastructure. After failures, inspect
the actual saved state before retrying.

## Labels and triage

Use only `bug`, `enhancement`, `documentation`, `needs-review` and `agent-ready`.
`needs-review` identifies backlog items needing maintainer discussion, investigation
or triage; it is not a code-review stage. `agent-ready` records that the maintainer
has discussed and approved the written scope. Apply it only on explicit instruction;
it is not a dispatch command and does not authorize selecting work independently.
Keep security, mail and compatibility requirements in the issue text and
engineering rules instead of adding more labels.

Planning-only issue creation/triage does not select implementation; follow the
[root task authorization](../../../AGENTS.md#direct-codex-workflow).
When explicitly asked to mark an agreed issue ready, use supported GitHub label operations. The skill changes
planning labels only; it never contacts a coordinator or starts a worker.
Remove `needs-review` only when its outstanding triage questions are resolved.
If material questions remain, retain it and explain what needs discussion rather
than inferring a decision. Preserve existing approvals; do not bulk-promote work.

## Native planning

- Use native parents/sub-issues for genuine feature decomposition. Check the
  existing parent before attaching or moving a child; avoid unnecessary nesting.
- Use native blocking dependencies only for real prerequisites. Verify direction
  and prevent cycles; a parent is not blocked by every child merely to show progress.
- Priority is optional. Leave Effort unset for new work; preserve existing values
  and shared field definitions. Do not create effort/priority/status/epic labels,
  deadlines, story points or sprint requirements.
- Use existing Backlog/Todo/In progress/In review/Done and terminal statuses.
  `In review` covers an open PR through peer and maintainer review; add no extra status.
  `needs-review` means backlog discussion, not that PR state. Opening a draft or
  normal PR is not proof that its issue is complete.
- On explicit task selection, check for existing work, mark In progress and record
  machine/checkout/branch in an issue comment. Preserve existing implementation
  and PR history; do not assign or start another agent automatically.
- Assign genuine owner decisions to the maintainer. Preserve existing assignments;
  leave other candidates unassigned until work starts unless requested otherwise.
- Preserve issue bodies, decisions and history. When retiring old labels, keep
  material security/mail/compatibility context in the body. Archive unused
  labels rather than deleting historical classifications when supported.

## Views and artifacts

Reuse existing views for Needs review, Agent ready, In progress, PR open and the
backlog; an existing Agent queue view is only a list for manual selection. Use
supported filters and expose status, assignee, parent and optional priority where
useful. No mandatory Effort column or effort-based ordering is needed. Verify
actual results; report unsupported filters/sorting instead of duplicating trackers.
Do not change account-wide status or field definitions as part of repo cleanup.

Keep substantial plans/reports in existing native artifacts when available and
requested; update rather than duplicate. Simple issues need only concise scope,
constraints and acceptance criteria. Never upload secrets or private data.

Check applicable approved visuals against [root visual handoff rules](../../../AGENTS.md#github-planning)
at issue creation or later approval; verify the published reference before handoff.

## Finish

Read back changed labels, bodies, statuses, fields and relationships. Report what
changed and any limitations with useful links. Leave issue closure to the maintainer
unless explicitly requested. Tracker cleanup never authorizes a PR merge,
deployment, implementation or restarting Betalab.
