# Expanded query preview contract

This is the tested query slice after the creation-reference checkpoint. It adds
no database table or derived body index; the SDK fixture is separately pinned and
upgraded only at a coordinated safe point.

Email/query accepts signed position, anchor and signed anchorOffset. The anchor
is looked up after filtering/sorting/collapse; if present it overrides position,
and a missing anchor returns anchorNotFound. Negative positions count from the
end, clamped at zero. Without an anchor, anchorOffset is ignored. limit defaults
to50 at this historical checkpoint and explicit null clamps to1000. The later
[Email/query boundary](email-query-preview.md) deliberately amends raw omission
and null to the same1000 cap, with typed SDK omission kept as explicit50. Zero
returns no IDs and the enforced limit is returned.
The current preview rejects queries above10,000 matching uncollapsed Emails rather
than silently truncating. The query state version changes with the ordering contract.

Filters can be conditions or AND/OR/NOT operators. NOT means none of its children
match. Empty AND/NOT match all; empty OR matches none. Bounds are eight levels and
64 total objects/condition terms. Supported condition properties are:

- inMailbox, inMailboxOtherThan (at least one membership outside the supplied list).
- before (exclusive), after (inclusive), minSize (inclusive), maxSize (exclusive).
- hasKeyword, notKeyword, allInThreadHaveKeyword, someInThreadHaveKeyword,
  noneInThreadHaveKeyword; thread tests include every live Email in the group.
- hasAttachment; subject/from/to/cc/bcc case-insensitive substring matching against
  complete decoded parsed headers. Query text is bound data, not SQL or a pattern.

Unknown supported-shape conditions return unsupportedFilter. Malformed types,
operators and excessive complexity return invalidArguments. text/body/arbitrary
header searches remain unsupported; the bounded64KiB body display cache is not a
complete search index and does not justify a full-text search claim.

Email sorts accept up to four receivedAt/size/sentAt or hasKeyword/
allInThreadHaveKeyword/someInThreadHaveKeyword comparators. Keyword comparators
require keyword. Boolean false sorts before true ascending; null sentAt sorts
before known dates ascending. Structurally valid string collations are ignored
for these non-string properties; wrong types are invalidArguments. Remaining
sorts return unsupportedSort. UUID ties are stable. At this expanded-query
checkpoint Mailbox/query retained name sorting and an empty filter. The later
[Mailbox query preview](mailbox-query-preview.md) separately completes that path;
its default/strict arguments and policy do not change Email/query.

Queries return canCalculateChanges=false. Mailbox/queryChanges and Email/queryChanges
validate current account access and return cannotCalculateChanges for full query
reconciliation. Durable object /changes remains available; no invented query diff.
Session state includes advertised capabilities as well as visible account grants,
so adding a query feature/method changes discovery state across an upgrade.

Tests must cover boolean truth tables, thread-wide keywords, foreign IDs under
NOT, date/size boundaries, literal wildcard/SQL-looking header text, sort ties,
collapse-before-anchor/window, negative offsets, limits, revoked accounts and
explicit resync/unsupported errors. SDK types follow only after actual runtime checks.

[Exact-source evidence](evidence-query-2026-12-18.json) records67 PostgreSQL HTTP
and67 verified-TLS cases,37 Rust tests, warnings-denied Clippy and old-binary
upgrade preservation including Session capability-state invalidation.
