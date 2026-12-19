# Guarded message mutations

The server SDK exposes `mail.setMessages` over the existing `Email/set` operation.
It changes flags and folder memberships and permanently deletes messages; drafts
and cross-account copies retain their separate facades. There is no application
mail mirror, engine endpoint, schema change or new capability.

The selected contract is recorded in [issue 5](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7861908127).
The engine remains authoritative for current grants, shared state, memberships,
stable Email/thread identities and durable change history.

Callers supply a frozen nonempty `ifInState` and at most 100 combined updates and
deletions. Target and account IDs use canonical lowercase UUID spellings. Duplicate
deletions and update/delete overlaps are rejected before transport. Patch maps support
whole `keywords` or `mailboxIds` values and single-child JSON Pointers. A child is
true or null; a whole map is true-valued, with at most 64 valid keyword atoms or
1..100 mailbox UUIDs. The final membership set must remain valid in the engine.
The SDK cannot validate that final set from a patch without reading current state.

The same patch schema serves `updateMessage`. JSON Pointer escaping is required for
keyword slash/tilde data. This intentionally narrows the raw preview's behavior,
which treats an unescaped slash in a keyword suffix as literal data. Root/child
collisions and invalid escapes are rejected without a request; `mail.call` retains
the raw boundary for explicit compatibility needs.

The returned old/new state and every per-ID result remain visible. Successful and
failed outcomes must form complete, disjoint partitions of the requested update
and delete IDs, bound to the requested account. Unknown private descriptions are
discarded. A successful HTTP response or batch does not imply every item succeeded.
There is no creation, vendor mutation UUID, automatic retry or refreshed guard.
After uncertain transport or an invalid response, reconcile canonical state before
making another intent; do not infer that the write failed.

Verification includes 62 passing SDK contract tests, package/web type checks and a
committed synthetic integration journey in `apps/web/tests/messages.test.ts`.
The journey creates one fresh tenant, two independently authenticated principals
and one shared account; it uploads synthetic MIME without sending. It exercises
escaped flags, whole-map replacement, stable-ID folder moves, current read-only and
revoked grants, partial missing-ID results, stale-state refusal and deletion history.
It checks raw S3-backed bytes and unchanged peer views around rejected calls, then
disables only its new tenant. The actual journey passed in 2.838s. A separate
read-only verifier confirmed all seven prior SES delivery records, conversation
IDs and canonical byte hashes remain equal, with zero sends. See the
[source-attributed evidence](evidence/message-mutations-integration.json) and the
[owning PR](https://github.com/krokhale/kurriermail-platform/pull/24) for assigned review.

UI work is deferred. This SDK slice does not establish full standard JMAP Mail,
external JMAP credential interoperability or PostgreSQL native-client parity.
