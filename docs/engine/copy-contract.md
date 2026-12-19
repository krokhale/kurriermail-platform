# Cross-account Email/copy preview

Selected next slice for [issue5](https://github.com/krokhale/kurriermail-platform/issues/5),
stacked after the reviewed MIME checkpoint. The bounded implementation follows the design recorded before code. Independent
engine review and actual SDK/S3 qualification passed at the revisions in the
evidence artifact; no full standard Mail or external-client claim follows.

## API and results

The method uses RFC8620 section5.4 and RFC8621 section4.7 semantics. Source and
target accounts must differ. Copy success and an optional implicit source deletion
have separate outcomes; a cleanup failure never undoes committed destination copies.
Both response tuples use the incoming method call ID.

Arguments are `fromAccountId`, `accountId`, optional/null `ifFromInState` and
`ifInState`, `create`, `onSuccessDestroyOriginal` (default false), optional/null
`destroyFromIfInState`, and optional `kurrierClientMutationId` UUID. At most100
creation entries use the existing creation-key syntax/limits. Each entry contains
source `id`, explicit target `mailboxIds`, and optional `keywords`/`receivedAt`.
No MIME/header/body overrides are accepted. Target memberships must be nonempty,
all true, and refer to existing target folders. Keywords retain the existing
64-key/128-byte IMAP-atom bounds; receivedAt uses uppercase UTC Z and existing
PostgreSQL microsecond granularity. Unsupported finer precision/leap seconds and
zero fractional forms reject as invalidProperties. Reads preserve nonzero stored
fractional precision instead of rounding it down to seconds. Missing
keywords/date preserve source values, while an empty keywords map clears flags.
Source-folder IDs are never inferred as target folders. Record/account IDs use
the returned canonical UUID spelling; noncanonical aliases do not identify records.

`created` contains new id/blobId/threadId/size records; `notCreated` contains
per-item `notFound` or `invalidProperties` (with field names). Empty outcome maps
are null. Invalid neighbors do not discard valid copies. Account/state/argument
errors before copying make no writes. Hidden/foreign sources use
`fromAccountNotFound`; targets retain accountNotFound/forbidden behavior. Same-account
copy rejects with invalidArguments. Fatal database/UID failure rolls phase1 back.

The copy response precedes one implicit Email/set success/error tuple when deletion
was requested and at least one original was successfully copied. Zero successful
copies omit the implicit tuple and complete as a no-op. Only successful ORIGINAL
source IDs are eligible for deletion; repeated copies of one source deduplicate that
cleanup list. The exact destroyFromIfInState value guards the second phase. An
implicit stateMismatch/forbidden/accountNotFound result leaves destination copies.
Per-original missing records use notDestroyed:notFound. Later JMAP calls receive
successful creation bindings and may use result references to either tuple.

## Exact tuple and finite error shapes

A successful primary tuple is `["Email/copy", CopyResponse, callId]`, where
CopyResponse contains fromAccountId/accountId, oldState/newState and nullable
created/notCreated maps. Each created value has id/blobId/threadId/size. Each
notCreated value is `{type:"notFound"}` or
`{type:"invalidProperties",properties:[fieldName,...]}`. There is no implicit
success/move label on this response.

Primary method errors are `["error",{type:code},callId]`, with code limited to
invalidArguments, accountNotFound, fromAccountNotFound, forbidden, stateMismatch,
idempotencyConflict or serverFail in this slice. No copy-success tuple is fabricated
for a phase1 failure. Input missing/non-string id is invalidProperties; a valid but
absent source UUID is notFound. Unsupported fields and invalid metadata identify
only property names, never echo message values in error descriptions.

When needed, the second tuple is `["Email/set", SetResponse, callId]` or
`["error",{type:code},callId]`. SetResponse has source accountId, oldState/newState,
nullable destroyed and notDestroyed, plus null created/notCreated/updated/notUpdated.
Per-ID notDestroyed values are `{type:"notFound"}` or `{type:"forbidden"}`. The
implicit method-error code is accountNotFound, forbidden, stateMismatch or serverFail.
Target access loss is a cleanup forbidden outcome. Semantic denials/state failures
and successful per-ID outcomes are terminal; serverFail from an interrupted/database
cleanup can remain pending (a commit acknowledgement may itself be uncertain).
The persisted journal resolves that ambiguity on explicit retry.

Neither the internal journal wrapper nor its source/target hashes are exposed as
new wire properties. The SDK returns the primary partial result and a distinct
nullable cleanup success/method-error outcome; it must not treat created IDs as a
completed move. Unknown response binding/codes fail validation, and no error triggers
automatic mutation replay.

## Canonical operations and permissions

Only current source Read and target Modify permit copying; administration and
Send-as confer no implicit mail access. Both accounts belong to the verified actor's
tenant/application. Each copy gets a fresh logical Email, raw blob wrapper and target
membership UID; duplicate content/Message-ID remains allowed. Target thread
assignment uses the existing account-scoped header/subject rules, not source thread
IDs or provider-key grants. Credentials, grants, aliases, submissions and provider
attempts are never copied or created.

Copy reuses the immutable canonical object hash and derived metadata without S3
loads, publication or MIME reinterpretation. No payload duplication, schema change
or new store is needed. The existing parsed-body cache tradeoff remains. Raw reads
and Email-derived part IDs authorize the new target Email normally. Copied messages
retain exact raw bytes; source receivedAt/flags/memberships stay untouched by copy.

Before source cleanup, current access to both accounts and source Modify are checked
again. Explicit cleanup safety policy: at least one committed destination copy for
each original must still exist under the recorded target/hash; otherwise retain that
original and return notDestroyed:forbidden. Unrelated target changes do not block
cleanup. This policy avoids deleting the last remaining copy during a mailbox race.

## Typed durable replay

The optional UUID uses the existing actor+tenant+target-account mutation journal.
Its fingerprint includes the method and frozen resolved request; only the digest,
operation metadata and results are persisted, never canonical request JSON or MIME.
A typed/versioned result wrapper has:

- operation Email/copy and version1;
- phase copyCommitted or complete;
- immutable copy response and source account;
- successful source-to-target ID/hash mappings and frozen cleanup state guard;
- optional terminal implicit success or finite method error.

Phase1 commits successful copies, their changes/audit and the journal together.
If no cleanup is needed it stores complete immediately. Phase2 is a separate
transaction: source deletions and the terminal journal result commit together.
It reuses the existing deletion operation. Permission/state/safety/notFound
outcomes complete the journal, even if a membership/source Read/target Modify
revocation occurred after phase1. Recording that private operation denial is a
trusted receipt update and does not restore permission or authorize mail changes.
Only an unexpected database failure or interrupted/cancelled execution leaves
copyCommitted pending after an attempted cleanup.

For an already resolved actor, replay-entry loss of source Read or target Modify
privately closes only a same-digest, same application/tenant/principal/target/UUID
pending receipt as complete with cleanup forbidden. The request still returns its
original safe denial without copy metadata or mail mutation. Missing, mismatched
and already-terminal intents are unchanged. Membership/tenant failure before actor
resolution is a no-write boundary; this is not a universal historical-grant fence.

A pending operation has no background automatic deletion. An explicit identical-UUID
retry first checks current source Read and target Modify before exposing cached
metadata, then resumes cleanup without copying again. Each actual deletion phase
rechecks current permissions. Previously observed terminal denials never reactivate
when rights return. A crash-pending receipt that has not observed a denial remains
inert until an explicitly authorized retry. Terminal results replay unchanged before
old state guards; deleted target records are never recreated. A changed payload with
the same UUID conflicts. Partial per-item failure is terminal for that intent; a
corrected new intent should include only the failed items.

Without a UUID, standard copy has an ambiguous-response risk: clients must use
explicit guards/reconciliation and never automatically repeat a copy. The SDK
requires a caller-stable mutationId, retains the request bytes, and requires a
frozen destroyFromIfInState for move intents. It returns created/notCreated and the
separate cleanup outcome instead of discarding committed IDs on cleanup failure.
Transient phase2 failure returns the committed copy response plus implicit serverFail
when a response can be sent; an explicit same-key retry may resume that pending work.

## Qualification

Preview crossAccountCopy is advertised only after isolated tests. Cover exact bytes,
fresh IDs/UIDs/target threads, metadata overrides, headerless and malformed-MIME raw
copies, duplicate logical deliveries, mixed per-item errors, both source/target guards,
zero-success no-op, actual original-ID deletion, separate cleanup state/permission
failure, destination disappearance, current-grant replay denial, restored-rights
terminal replay, concurrent same-key requests, changed-payload conflict, crash/restart
between phases and injected transaction/UID rollback. Observe only finite outcomes
and counts, not message fields or IDs. Use disposable synthetic tenants/accounts;
existing development grants, seven SES jobs and active fixtures remain unchanged
until a separately checked candidate is qualified. No sending or AWS change.

This adds a bounded preview operation, not standard Mail capability completion.
References: [RFC8620 copy](https://www.rfc-editor.org/rfc/rfc8620.html#section-5.4),
[RFC8621 Email/copy](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.7).

[Author evidence](evidence-copy-2026-12-19.json) records78 HTTP/78 verified-TLS
cases,50 ordinary Rust tests and four explicitly executed copy PostgreSQL probes.
The subsequent denied-replay amendment has five explicit PG probes, focused
HTTP/TLS checks, independent recheck and a final actual SDK/S3 journey. Seven
prior SES job hashes/outcomes remain preserved with zero new sends.
