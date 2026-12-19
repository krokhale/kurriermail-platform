# PostgreSQL mail preview

This is the tested preview API for Kurriermail's first real Mail tab. Discover `urn:kurriermail:params:jmap:mail-preview`; no standard JMAP Mail/submission capability is advertised. Management credentials do not read this data. Every operation is delegated to a current tenant member and checked against current account grants.

## Supported methods

- `Mailbox/get`, `Mailbox/query`, `Mailbox/changes`, `Mailbox/set`.
- `Email/get`, `Email/query`, `Email/changes`, `Email/import`, `Email/set`.
- `Core/echo`.

`using` includes core and preview for mail calls. Replies use the normal `methodResponses` tuples and opaque `sessionState`. Unsupported fields/filter/sort options produce explicit errors. Standard mandatory Mail, submission, result-reference and broader query behavior remain incomplete; a passing preview is not full protocol conformance.

`Mailbox/get` accepts accountId, optional ids/properties. Fields are id/name/parentId/role/sortOrder/counts/myRights/isSubscribed. Accounts initialize five protected role folders. Empty custom-folder creation, rename/reparent and deletion work; sibling-name uniqueness allows the same leaf under different parents. Cycles are refused. Nonempty/parent deletion returns mailboxHasEmail/mailboxHasChild; role-folder mutation is forbidden. No recursive purge is implemented. Subscription state is presently always true and not writable in the preview.

`Email/query` accepts accountId; optional filter with inMailbox/hasKeyword/notKeyword; receivedAt sort (default descending with stable UUID tie-break); position (maximum 10,000), limit (maximum 1,000), calculateTotal. Thread collapsing is implemented in the later conversation milestone. The [expanded query contract](query-contract.md) subsequently adds anchors, signed pagination, boolean/header filters and multi-comparators; body/text search remains unsupported and queryChanges explicitly requests full reconciliation. Mailbox query has optional name sorting and no nonempty filter. Query results explicitly report canCalculateChanges=false.

`Email/get` requires ids (maximum100, empty for state only), optional properties, fetchTextBodyValues/fetchHTMLBodyValues/fetchAllBodyValues and maxBodyValueBytes. Supported properties: id/blobId/threadId/mailboxIds/keywords/size/receivedAt; subject/from/to/cc/bcc/replyTo/sender/messageId/inReplyTo/references/sentAt; preview/hasAttachment/textBody/htmlBody/attachments/bodyValues. Body values are empty unless a fetch flag requests them. UTF-8 truncation preserves character boundaries and isTruncated. Cached text/HTML decoded content is bounded to64KiB total; parts list metadata only. Mail dates use UTC RFC3339. The original preview used singleton groups; the later [thread/reply milestone](thread-reply-contract.md) adds reference-and-subject grouping while preserving published IDs. Full bodyStructure, body part download and rich MIME transformations are not implemented by this preview. The product must apply its normal safe rendering policy to HTML.

## Bytes, identity and mutation

POST the raw message to the Session uploadUrl, with Content-Type message/rfc822 or application/octet-stream, then call Email/import with `{ accountId, emails: { creationId: { blobId, mailboxIds, keywords?, receivedAt? } } }`. Upload returns201 with accountId/blobId/type/size. Upload handles are private to their principal until import, expire after one hour and are not published as messages. Import verifies current access before and after object work. Malformed MIME beyond the parser bounds returns invalidEmail, preserving the original upload.

The store publishes/checksums/readbacks immutable bytes before metadata acknowledgement. Data operations use a four-operation blocking object gate; transfers have a separate four-request gate. Messages remain bounded buffers up to16MiB; this is not a streaming implementation. A stored backend identity fences PostgreSQL metadata against silently redirecting to a different filesystem root or S3 namespace.

Original-message downloads use authorized opaque e_UUID references, never a caller-selected object key. The returned bytes match the accepted upload exactly. Attachment parts remain inside the original MIME. Identical independent imports remain distinct Email objects even when they share an immutable blob. An import may be repeated intentionally; the preview does not invent message-content deduplication or automatically retry an uncertain import.

Email/set supports whole keywords/mailboxIds maps, their JSON Pointer patch entries, destroy and optional ifInState. Raw content edits/create are unsupported; import a new immutable draft object. Flags are shared across authorized users. A move changes memberships and destination UID atomically while keeping logical Email ID/blob/remaining memberships stable. Repeating an already satisfied patch allocates no new UID/state. Empty membership requires explicit destroy rather than silently deleting mail. Read-only users cannot mutate. Default folder-role protection is enforced in the same kernel as API rights.

Changes/tombstones share the mutation transaction and use account-locked committed counters rather than uncommitted global sequence allocation. Per-type state is opaque and account-bound. Change paging does not split one committed checkpoint; a checkpoint larger than requested maxChanges or a history scan above10,000 entries returns cannotCalculateChanges for a full resync. No history pruning currently occurs. Queries capped above the preview limits reject rather than return silently truncated success.

Durable audit stores the acting principal separately from the shared account. Operational stdout contains only allowlisted technical outcomes and fresh diagnostic IDs; no message metadata, business IDs, request bodies or credentials. Immutable blob garbage collection and expiring-upload byte cleanup remain unimplemented; deleting metadata never purges peers' referenced bytes.

## Evidence and remaining boundaries

The preview regression adds exact Unicode byte/decoded-body checks, private-upload ownership, shared reads/flags, duplicate-byte independent identities, paged changes, stale-state rejection, stable moves/UID allocation, tombstones, readonly/foreign/revoked denial, hierarchy conflicts/cycles, role protection, process kill/restart and backend fencing. HTTP and verified-TLS runs use disposable PostgreSQL databases, not the application development account. Imported native-client and SQLite backup evidence remains separate.

The hosted runtime has no SMTP Internet transport, inbound SES, native PostgreSQL IMAP/SMTP/DAV adapters, provider-domain readiness, scheduling, public listener or PostgreSQL backup/restore command yet. The existing backup CLI still targets the imported SQLite profile. Device credential records are implemented, but this preview does not claim external-client authentication works against the new metadata. No production migration or deployment is implied.

The [committed mail-preview evidence](evidence-mail-preview-2026-12-18.json) records fourteen passing real PostgreSQL cases on each HTTP and verified-TLS transport, 33 imported Rust tests and warnings-denied Clippy with exact source/log hashes. The running application fixture is separately pinned; browser mail-tab evidence belongs to the application lead.

The later [live-update preview](live-updates.md) advertises events after its own connected-stream and expiry checks; older fourteen-case evidence remains attached to its original source.
