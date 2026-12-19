# Bound email queries and mailbox pages

One `queries.ts` owner now defines the existing Email filter/input/result schemas,
`queryMessages` helper and native result binder. `createMailClient` composes that
helper and uses the same binder for all three Email/query aliases in its existing
seven-call `getMailboxPage`. The previous duplicate schema/helper in `mail.ts` is
removed. Existing public `MessageQuery`/`MessageFilter` names, optional fields,
signatures and reexports remain; no new transport, capability gate or error map.

The [frozen engine contract](https://github.com/krokhale/kurriermail-platform/blob/ba2ac4e4f3e3397b81e2aca5cff840adfcaf223b/docs/engine/email-query-boundary-proposal.md)
was [recorded before runtime edits](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7868188500).
Its raw omitted/null limits both choose the1000-result server cap. The SDK sends
explicit50 when limit is omitted or undefined, preserving its historical caller
default. Explicit null and safe numeric limits, including values above1000, are
forwarded unchanged; native results are bound to min(requested limit or1000,1000).
Caller-owned input objects and supplied strings remain unchanged. The page already sends its own
explicit0..100 limit, which stays unchanged.

Typed account/folder/anchor IDs use canonical issued lowercase UUIDs. Raw
`mail.call` retains the engine's protocol Id boundary and explicit leaf/date
compatibility. Existing non-null typed filter/sort and ISO offset-date subsets
remain; UTF-8 text is bounded without NUL. The depth-eight/object-plus-condition-
key64 iterative preflight still precedes recursive Zod parsing. There is no new
search grammar, matching rule, Date conversion or creation-reference traversal.

Responses must match the account and contain canonical, unique IDs in wire order.
The SDK rejects malformed IDs instead of sorting, normalizing or deduplicating
them. Query states are nonempty, well-formed UTF-8 within2048bytes and remain
opaque. Safe positions/counts and request cardinality are checked; optional returned
limit may be lower but cannot exceed the known effective request bound. Total is
present exactly when requested. A nonempty interval must fit a supplied total,
checked by subtraction; an empty position beyond total remains valid. Without an
anchor, nonnegative positions echo; negative positions are checked against total
when supplied. No state advancement is required for pure reads.

Every page Email/get must partition its corresponding query IDs into unique
list/notFound results. Thread/get must partition first-order unique thread IDs
derived from the actual Email/get list; summary thread IDs are canonical too.
Full Thread membership may include messages beyond the visible selection. Query,
Email and Thread states remain separate, Get order may differ, and legitimate
deleted selections remain visible through notFound. Available rows retain query
order. Flags use the existing separate thread-wide query results; this batch is
not an atomic snapshot. Metadata reads do not invent empty MIME fields or load
raw bodies.

Unsupported filters/sorts, missing anchors, capacity failures, revoked access and
explicit full resync remain safe method errors. No automatic retry, page-following
or fabricated query diff is introduced. The raw queryChanges method remains
available; a typed helper whose only result would be failure is not added.

Owning validation passes130 SDK fixtures (887.109083ms), SDK/application types,
Biome/format/whitespace and local links. Fourteen added fixtures cover frozen
inputs/defaults, existing filter boundaries, malformed query accounts/IDs/states/
counts/windows, optional totals/limits, all three page query aliases, all four Get
partitions, canonical summary thread IDs, shuffled/missing selections, full Thread
members and safe errors without a second request. A retained unchanged-SDK probe
accepted duplicate query IDs before this fix and now rejects them. The first lint
check required export ordering only; no runtime assertion was weakened.

Independent SDK and engine reviews pass. The unchanged572-line
`pnpm test:mail-query` journey passed its first actual S3 run in3816.276208ms
(process4190.687708ms). It seeded61 independent Emails from3exact sources/threads,
exercised all17conditions/six sorts, windows/defaults/collapse/full-thread flags,
and retained complete metadata/state/bytes across pure queries. Ordered query→
delete→Get preserves notFound; cached-reader revocation uses a post-ACL baseline.
Only its fresh tenant is disabled in finally, with no submissions/maintenance.

The preserving dev restart retained all32tables/247columns, nine migration records,
four configurations and binding. Separate read-only proof retained all7 prior
provider statuses/canonical hashes/threads, with zero new sends. [Public evidence](evidence/mail-query-integration.json)
separates author, independent and actual checks, including native raw lexical-number
cases versus SDK JSON.stringify coverage. A first qualifier type check needed a
JSON-record annotation for raw-limit union fixtures; import ordering was fixed,
without weakening assertions. Final backend docs/source-equivalence passes and the original engine lineage is
merged through main. Normal main integration preserves exact SDK/runtime/test
source hashes; linked PR reports track final lineage review, readiness and merges. No schema/search/history,
provider/UI/production or full standard-Mail/client claim follows.
