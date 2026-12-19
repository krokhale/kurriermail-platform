---
name: add-feature-logging
description: Add typed operational logging to Kurriermail feature flows using the host runtime and released Beta Lab SDK. Use for new meaningful operation boundaries or approved instrumentation of existing flows.
---

# Add feature logging

Follow [root policy](../../../AGENTS.md#operational-logging) and the
[logging conventions](../../../docs/logging.md). This skill does not select
other flows or authorize receiver provisioning, forwarding or deployment.

## Read the contracts

Read the [pinned Beta Lab guide](https://github.com/krokhale/betalab-platform/blob/logging-v0.2.0/docs/logging.md#operation-observation-node)
and inspect the owning package's actual dependency pin/public exports before
using an API. The Node host facade currently pins logging-v0.2.0. Logging and UI
releases are independent. Generic SDK gaps belong upstream rather than in local timing,
context or transport copies. Rust integration remains an engine-lead decision;
the Node operation observer is not a Rust API.

## Choose the owner and observation

Keep typed event definitions/classifiers with the owning feature. Hosts supply
trusted logger capabilities, identity, configuration and lifecycle; features must
not initialize senders, select credentials from requests or fall back to another
service's runtime. Keep Node-only modules out of client exports.

Normally emit one completion for a meaningful business operation, with explicit
`succeeded`, `rejected` or `failed` outcomes. Add stages/retries only for a concrete
diagnostic need. Decide which layer observes each boundary to avoid accidental
duplicates. Framework hooks cover captured failures, not every caught business
error; form-result mapping does not itself describe an operation.

## Define safe outcomes

Use `defineEvents`, strict Zod schemas and inferred types for Node events. Define
feature-specific allowlisted code enums and valid outcome/code combinations;
retain finite nonnegative `durationMs`. Expected validation/access/conflict
rejections normally use `info`, unexpected infrastructure failures `error`.

Allowlist technical enums and bounded counts. Exclude message content, subjects,
addresses, attachments, form inputs/results, records, customer/workspace/account
IDs, credentials, raw errors/stacks/provider messages, URLs/headers, cookies,
SQL parameters and uploads. Diagnostic IDs must be independent of business,
session and submission IDs. SDK filtering is only a backstop.

## Use the host and SDK

For Node operations use `observeOperation` from `@betalab/logging/node` with the
selected version's `{ operation, events, event, classifyResult, classifyError }`
contract and existing work callback. Inspect actual exports first. The SDK owns
fresh context, monotonic timing, safe emission and once-only work execution.
Classifiers are synchronous and return `{ level, data }`; the SDK supplies duration.
A thin feature adapter can retain safe classification before `handleAction` maps
causes to translated results. Never infer causes from translated messages or log
a private result wrapper.

Observe committed success after the transaction. Keep revalidation/redirects outside
that boundary when they do not determine persistence. Preserve original returns,
throws, drafts, grants, retry policy and framework control flow. Telemetry failure
must never replay writes or convert committed success into failure. Use bounded
SDK delivery; do not network-flush every completion. Missing events prove neither
failed work nor complete collection.

## Verify

Use [verify-changes](../verify-changes/SKILL.md) for success, expected rejection,
unexpected failure and preserved persistence/result behavior. Use synthetic private
markers to check payloads and observation/delivery outages. Cover host/context
isolation when composition changes; reuse unchanged SDK evidence instead of
retesting its internals for every feature. Update the owning feature's actual
coverage/gaps. Distinguish adapter/SDK tests, real database/browser/protocol checks
and active forwarding. Telemetry is separate from audit and durable mail state.
