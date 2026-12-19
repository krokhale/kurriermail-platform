# Operational logging conventions

Adapted from BCDF's newer host/feature integration, using the
[Beta Lab logging-v0.2.0 contract](https://github.com/krokhale/betalab-platform/blob/logging-v0.2.0/docs/logging.md).
That release is the reference baseline (source
`83c96461f20ee7bb112f1c11a73a21f87a9e9ed8` recorded by BCDF). The Node host facade
now pins that released package; inspect its actual public API when extending it;
logging and UI/Mantine releases are independent.

## Ownership

Each feature owns strict typed event schemas and allowlisted outcome classifiers.
Hosts own process identity, environment, actual release revision, secrets,
delivery, activation and lifecycle. Shared features receive a trusted host
capability; they never initialize another service's sender or select credentials
from request data. No central all-feature event catalogue is required.

For Node operations, use the released SDK's `defineEvents` and `observeOperation`
through a thin feature adapter when useful. The SDK owns operation context,
monotonic timing and safe emission. Do not copy its machinery into each feature.
Rust must use a separately agreed compatible integration, not a presumed Rust
version of the Node package. No Rust transport/schema implementation is chosen yet.

## Outcomes and privacy

Normally emit one meaningful completion, with `succeeded`, `rejected` or `failed`,
bounded duration and feature-specific safe code enums. Expected validation/access/
conflict rejections are ordinarily informational; unexpected infrastructure failures
are errors. Stage/retry records need a concrete diagnostic purpose.

Classify before mapping causes to localized form errors. Observe transaction
success after commit; cache invalidation and redirects remain outside that boundary
when they do not determine whether the write committed. Preserve return/throw,
permission, retry and draft behavior. Do not classify normal framework redirects
or not-found as incidents. Framework capture and handled feature outcomes have
different coverage; neither automatically covers the other.

Allowlist technical enums and bounded numbers. Exclude message bodies/subjects,
addresses, names, customer/workspace/account IDs, attachments, form values, raw
errors/stacks/provider responses, URLs, headers, cookies/tokens, SQL parameters and
private configuration. Use diagnostic correlation IDs independent of business,
session and submission identifiers. Filtering is a backstop, not permission to
serialize arbitrary objects. Mail/audit operational needs beyond this policy need
an explicit separate design rather than leaking customer data into telemetry.

## Host delivery and lifecycle

Use one runtime per host/process, reused across module reloads, with reviewed
framework hooks and bounded shutdown/flush. Start Node logging outside render
context; do not make pages dynamic for diagnostic randomness/timestamps.
Use route-file templates rather than customer URLs for framework failures.

Follow released SDK bounds instead of implementing an unbounded queue, retry loop
or disk spool. Delivery is best effort; coverage/drop records can themselves be
lost. Missing events do not prove failed work or complete collection. An outage or
invalid delivery configuration must not replace application responses, replay
writes or turn a committed success into failure. Do not network-flush each completion.

Stdout-only structured logging is the starting convention. If forwarding is
selected, use independently provisioned Kurriermail project/service credentials,
a reviewed destination allowlist and actual safe release revision. Keep credentials
server-side in private configuration; no `NEXT_PUBLIC_*`, build arguments or image
layers. Never inherit BCDF project IDs, receiver credentials or private read grants.
The local hosts use stdout-only logging. No forwarding endpoint, receiver project
or receiver token is configured.

## Verification and coverage

Verify meaningful success, expected rejection and unexpected failure against the
actual business boundary. Check sanitized payloads with synthetic private markers,
outage behavior, no replay and host/context isolation where composition changes.
Reuse relevant unchanged SDK evidence; do not duplicate its internals per feature.
Document actual coverage/gaps, including handled errors and cross-service correlation.
Distinguish local adapter tests, database/browser/protocol evidence and active
forwarding. Operational telemetry is separate from durable processing, billing
records and audit history. See the
[feature logging skill](../.agents/skills/add-feature-logging/SKILL.md).
