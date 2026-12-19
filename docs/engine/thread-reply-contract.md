# Thread and reply preview contract

This is the hosted conversation milestone after `eeffa62`. Discover the existing preview capability; no standard Mail
capability claim follows from this document.

## Identity and late arrival

RFC8621 §3 leaves the grouping algorithm to implementations, but makes Email.threadId
immutable. Automatic merging would require destroying/recreating existing Email IDs.
We preserve accepted logical IDs instead. A conversation is account-scoped; subjects
alone never merge mail and Message-ID never deduplicates independent deliveries.

Valid Message-ID values are case-sensitive opaque identifiers without angle brackets.
Comments/whitespace around bracketed IDs are ignored; malformed values do not create
thread keys. Typed writes accept bounded modern ASCII msg-ids and reject control
characters/header injection. Original imported bytes remain authoritative and intact.

An additive table maps `(account_id, subject_hash, message_hash)` to a thread UUID.
Keys are SHA256 of the normalized subject and parsed ID, not raw content hashes.
The shared PostgreSQL normalizer strips repeated leading Re:/Fw:/Fwd: prefixes
with ASCII whitespace, removes ASCII whitespace and folds ASCII A–Z. Unicode
codepoints and arbitrary list tags remain unchanged; imported subjects stay intact.
Reference matching must also match this subject namespace. Selection runs under the existing account/
tenant mutation lock: first live mapped key in References order, then In-Reply-To,
then Message-ID. If none exists, allocate a new UUID. Reserve unknown ancestor keys
for that group, allowing a child arriving before its parent to group with the parent.
Never overwrite a live key's assignment. A bridge referencing two already published
threads joins only the first referenced live thread; existing objects stay stable.
This deliberate limitation avoids destructive conversation merges. Grouping is not
guaranteed identical across every possible arrival order of ambiguous bridges.

Existing singleton threads remain unchanged. Migration seeds keys deterministically,
preferring an existing own Message-ID over reference-only reservations, then oldest
receivedAt/id. Empty retired threads are not revived: future mail allocates a new
thread and may reclaim keys whose thread has no live Email. Index keys can outlive
messages; byte garbage collection remains separate.

## Reads and changes

`Thread/get` takes accountId, required ids (at most100), optional properties containing
id/emailIds. It returns accountId/state/list/notFound. Each thread's emailIds are
ordered receivedAt ascending, then UUID ascending. Unknown/empty threads are notFound.
The current account Read grant is required, including replay/reconnect paths.

`Thread/changes` accepts accountId/sinceState/maxChanges with the existing opaque,
account-bound change paging rules. First member creates the thread; later membership
adds/removes update it; deleting the final member destroys it. Mailbox totalThreads/
unreadThreads count distinct group IDs; mailbox rename/moves do not relabel threads. Flags/moves do not
change the Thread object. Thread hints are included in SSE when selected. Clients
reconcile with changes/get; hints are not a durable event log.

`Email/query` accepts collapseThreads (default false). Filter and sort first, then
retain the first matching Email per thread, then apply position/limit. total counts
the collapsed results. Existing query limits and canCalculateChanges=false remain.

## Reply preparation and draft bytes

Preview `Email/prepareReply` takes `{accountId,emailId,replyAll?:false}` and returns
`{accountId,emailId,to,cc,subject,inReplyTo,references}`. It reads the actual source
under current grants. To uses Reply-To, falling back to From. Reply-all also includes
original To/Cc; exclude current account's active aliases, deduplicate addresses
case-insensitively and never expose/copy Bcc. Empty recipients stay empty for explicit
editing. No quoting, sending or identity selection occurs automatically.

Subject gets one Re: prefix unless already present (case-insensitive). inReplyTo is
the parent's Message-ID list. References is the parent's References, or its single
In-Reply-To if References is absent, followed by the parent's Message-ID. Missing
identifiers yield empty arrays. Chains are bounded; overly long typed chains fail
validation rather than silently losing ancestry.

Draft create accepts optional inReplyTo/references arrays of validated bare msg-ids.
The structured MIME builder writes these headers; raw headers are not accepted.
Clients must retain the prepared header arrays in saved draft/retry snapshots and
send them on replacement; omitted arrays mean empty, not an inferred parent.
A new reply receives a fresh generated Message-ID and joins the reference group.
Replacing a draft retains its Message-ID while allocating a new logical Email ID
as in the existing immutable-draft contract. It retains its thread when normalized
subject is unchanged; an edited subject chooses a group in its new namespace. Current source validity,
ifInState, send-as and upload ownership are rechecked at the committing boundary.
Exact mutation replay returns the recorded IDs/bytes; it never generates another
Message-ID or sends again.

Acceptance covers ordinary/reverse-order chains, missing ancestors, duplicates,
malformed IDs/comments, case sensitivity, late bridges, separate accounts/tenants,
stable replacement/replay, Bcc privacy, Reply-To/reply-all/self exclusion, collapse
before pagination, thread tombstones, rollback/UID failure and restart persistence.
See the [coverage matrix](jmap-completeness.md) for remaining RFC surfaces.

[Conversation evidence](evidence-threads-2026-12-18.json): 51 HTTP and 51 verified-TLS
cases, 34 Rust tests, two explicitly run PostgreSQL probes and an old-binary upgrade
preserving metadata/IDs/bytes. Application SDK/browser evidence is separate.
