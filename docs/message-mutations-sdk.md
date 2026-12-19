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

## Update/destroy boundary refinement

The later [frozen engine contract](https://github.com/krokhale/kurriermail-platform/blob/cab416043b45a96b035c70ff6e9bf80230f26dcb/docs/engine/email-mutation-boundary-proposal.md)
was [recorded before implementation](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7869034800).
It selects the existing noncreate Email/set route. Vendor draft creation/replay,
submission patches, copy cleanup and shared mutation helpers retain their separate
contracts; no standard MIME creation or schema expansion is selected.

`createMailClient` now composes the existing message-mutation owner. The existing
`updateMessage` delegates to that same complete result binder, retaining its
per-item-error-to-throw behavior. The duplicate broad single-update result schema
and index-level composition are removed. Public names and parameters remain;
there is no new delete facade. A single update now sends the bulk owner's equivalent
empty destroy list and rejects unrequested outcomes as well as missing selections.

Guards and returned states are nonempty, well-formed UTF-8 within 2048 bytes.
States stay opaque: nullable oldState and successful no-ops remain valid. A guard
alias need not echo as oldState because the existing engine write-state decoder
can accept aliases while returning its canonical state. The SDK does not infer
state advancement from a successful patch or refresh a frozen guard.

The existing operation and whole-map limits are checked before nested schema
parsing/cloning. Folder IDs in typed patches are canonical lowercase UUIDs.
Shared keyword/mailbox map exports used by Import preserve their previous
validation; no global UUID, state or JSON policy changes. The typed subset keeps
rejecting null whole maps, duplicate deletes, update/delete overlaps and creation
references even where the refined raw engine accepts them. Use `mail.call` for
those explicit raw forms. No automatic retry or normalization is added.

The binder preserves nullable or older empty outcome containers and complete
per-operation partitions. Optional item-error properties contain at most the two
unique known roots keywords/mailboxIds; private descriptions remain stripped.
Raw overlap may produce willDestroy plus a delete outcome, but the typed input
continues rejecting overlap before transport. Existing finite method-error mapping
is unchanged, including the single-update fallback for unsupported item codes.

SDK owning fixtures/types and two retained before/after malformed-response probes
cover this refinement. The earlier 62-fixture and 2.838s journey above describe the
original checkpoint. Independent review, the reviewed engine handoff and a new
synthetic SDK/S3 journey remain gates for this later implementation.

The new `pnpm test:message-set` journey is committed for source review and remains
unexecuted until the reviewed engine handoff. It checks discovery and nullable
empty operations before uploads, seeds only a fresh synthetic tenant, and covers
mixed patch errors/atomic neighbors, reference collisions, raw alias distinctions,
default-clear/no-op states, duplicate deletes/overlap, changes and stable raw bytes.
Read-only and revoked cached sessions use post-ACL baselines; finally disables
only the new tenant. No submissions or maintenance are part of the journey.
