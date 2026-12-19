# Mailbox query and page SDK

This slice follows the [frozen engine contract](https://github.com/krokhale/kurriermail-platform/blob/7815f4acac484c3344d4ecee4d4078e6c04418a8/docs/engine/mailbox-query-contract-proposal.md),
[recorded before implementation](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7864673048).
It completes typed access to the existing Mailbox/query path. Assigned independent
engine/SDK reviews and actual SDK/S3 qualification pass against engine505ac3e.
See the [source-attributed evidence](evidence/mailbox-query-integration.json).

`queryMailboxes(actor, session, accountId, input)` returns accountId, queryState,
canCalculateChanges, position, ids and optional total/limit. It accepts the five
condition fields parentId, name, role, hasAnyRole and isSubscribed, bounded Boolean
AND/OR/NOT trees, name/sortOrder comparators, independent tree flags, positions
and anchors. Filter complexity shares 64 units across every object and condition
property, with at most eight levels. Sorts accept at most four comparators.

Typed accounts, anchors and parent IDs use canonical lowercase UUIDs; raw protocol
aliases are not normalized. Nullable filter/parent/role/sort/anchor inputs retain
their meaning. Signed positions and offsets use safe integers; explicit query
limits are 0..1000 or null. Omission/null retains the engine's 1000-result bound.
Unknown typed keys, invalid UTF-8 text, excessive byte lengths and unsupported
input shapes fail before HTTP. The raw method retains its broader protocol Id
and clamped-limit contract. Literal parent creation references are not supported
by this slice; existing result references can supply concrete IDs.

`getMailboxListPage` sends one request containing Mailbox/query followed by
Mailbox/get with the existing result-reference mechanism. Its limit is 0..100,
default 50; null is rejected rather than silently splitting a Get request. For example:

```ts
const page = await engine.mail.getMailboxListPage(actor, session, accountId, {
  filter: { parentId: null },
  sort: [{ property: "name", isAscending: true }],
  sortAsTree: true,
  limit: 50,
  calculateTotal: true,
});
```

The result is `{query, mailboxes}`. Query IDs retain server order, while the Get
envelope retains its own state, list order and notFound. Every selected ID must
have exactly one found-or-missing outcome. A deletion between the methods can
legitimately produce notFound; a revoked grant can reject Get. The batch is ordered
reads, with separate states, and does not provide an atomic snapshot. No helper
automatically follows pages, retries, splits requests or hides method failures.
The existing `getMailboxPage` remains the Email conversation-page helper.

Preview query helpers require features.mailboxQuery; preview pages additionally
require features.resultReferences. A standard Mail/Core capability path needs no
vendor feature. Query responses must bind to the requested account, contain unique
canonical IDs, respect the selected window and return total only when requested.
The SDK validates bindings and shape; the engine remains responsible for filter
semantics and current access. It does not infer ownership of an arbitrary query
ID or re-evaluate the query locally.

The engine retains its existing sortOrder=0 and isSubscribed=true projections;
this introduces no subscription or order persistence. Candidate and text-work
limits remain finite preview errors. Query changes still require explicit full
resynchronization; raw call exposes cannotCalculateChanges without a helper that
can only fail. Full standard Mail, external-client authentication, query history,
UI and remaining mailbox writes are separate work.

The existing Mailbox DTO and Get projection are shared unchanged with these
helpers. Owning SDK fixtures cover frozen inputs, capability gates, recursive
filter bounds, large ID windows, one-batch wiring, missing/shuffled results,
malformed-success bindings and finite failures without retries. Real-engine,
S3/provider-preservation and assigned peer results are recorded in that evidence.

`pnpm test:mailbox-query` is the committed API-only journey for the isolated dev
engine. It checks discovery before creating folders or uploading mail, then uses
only a fresh synthetic tenant: two accounts, two principals, 100 custom folders
and one imported message. It covers pages past the Get-all bound, filter/tree/
window oracles, unchanged mail bytes/states, guarded rename/reparent/delete and
current read-only/revoked grants. It finally disables only that tenant. The unchanged
committed journey passed in3.190589833s after the reviewed preserving upgrade.
A separate read-only verifier retained all seven previous SES job outcomes,
canonical hashes and thread IDs with zero new sends. No broader runtime rollout,
reconstruction or production qualification is implied.
