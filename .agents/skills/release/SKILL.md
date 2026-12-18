---
name: release
description: Assess Kurriermail release readiness, prepare a maintainer migration and deployment handoff, or inspect an existing deployment. Does not merge or deploy.
---

# Release

Follow [root policy](../../../AGENTS.md). Establish preparation, maintainer handoff
or post-deployment verification. A readiness assessment does not authorize rollout.
No release target or deployment command exists in the initial bootstrap.

Identify exact revision, baseline, affected services/packages and environment.
Distinguish web, independent Auth, engine and product jobs; inspect actual service
layout rather than assuming the proposed engine crates exist. Read PR evidence,
known limitations and owner decisions. Inspect established deployment targets and
commands; a remote alone does not identify a release destination.

Use [verify-changes](../verify-changes/SKILL.md) for relevant TypeScript/Rust checks
and behavior evidence, reusing only unchanged inputs. Review:

- Auth delegation, workspace/account grants and cross-protocol revocation.
- Message storage/byte integrity, durable queues, retry/replay, provider feedback,
  client compatibility and reconnect/change-state behavior.
- Paid entitlement, billing agreement continuity and quota/usage reconciliation.
- Schema/history, existing-data compatibility, backfill/locking, mixed-version
  service/SDK compatibility and rollback limits. Local authorized migrations are
  included; production migration execution remains maintainer-owned.
- Private config, dedicated resources, version pins and deployment order without
  exposing secrets; actual release identity and logging coverage/forwarding.
- Supported locales, user journeys, feature docs and external-client checks.

Only concrete risks block a release; do not promote every backlog item to a gate
or accept an unresolved data/security risk on the maintainer's behalf. Distinguish
implemented, reviewed, merged, deployed and operationally observed work.

Provide revision, target, results, migration/configuration needs, deployment order,
health/recovery checks and remaining actions. Separate application rollback from
restoring data and revocation state. Customer migration/cutover needs its own scope.
Only the maintainer merges/deploys; do not enable auto-merge, push deployment remotes,
publish releases/tags or change production configuration under this skill.

For requested deployed verification, prefer read-only revision/health checks. State
actual exercised flows; production writes need authorization and approved test users.
Report failures/partial state before recovery and never improvise destructive rollback.
Conclude ready, ready subject to named actions, not ready or inconclusive, with limits.
