# Bounded mail changes

`mail.messageChanges`, `mail.mailboxChanges` and `mail.threadChanges` reuse the
engine's existing durable journal. They return one page and never retry, loop,
bootstrap, fetch changed objects or convert a resync error into an empty page.
This boundary follows the [agreed engine contract](https://github.com/krokhale/kurriermail-platform/blob/e1ad8ad53fc0d7a75aceece88d5a13eaec35ee10/docs/engine/mail-changes-contract-proposal.md).
The engine contract is frozen at `e1ad8ad53fc0d7a75aceece88d5a13eaec35ee10`
and recorded [before implementation](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7865504458).
The contract is on the separate engine branch until its reviewed import; this SDK
change does not claim that the running engine already implements the refinement.

```ts
const delta = await engine.mail.messageChanges(actor, session, accountId, savedState, 100);
// Apply the returned lifecycle entries in the consumer's own reconciliation flow.
// Empty arrays do not mean completion; use hasMoreChanges and retain newState.
```

Typed accounts and returned object IDs use issued lowercase hyphenated UUIDs.
States remain opaque strings bounded to 2048 UTF-8 bytes. The optional numeric
limit is an integer from 1 through 1000; omission sends an explicit 1000 so the
response has a known bound. Raw `mail.call` retains the engine's nullable/larger
limit interface and protocol Id syntax. No client parser reconstructs a state,
validates a journal checkpoint, grants access, or normalizes an ID alias.

Each successful reply must match the requested account and echo `oldState`
exactly. The sum of `created`, `updated` and `destroyed` lengths cannot exceed the
explicit requested limit. UUID lists are individually unique under the selected
native typed contract. **Overlaps across lists are preserved**, as allowed by
[RFC8620 section 5.2](https://www.rfc-editor.org/rfc/rfc8620.html#section-5.2),
including their returned order and entry count. The SDK neither coalesces them
nor infers current object liveness from them.

A continuing page or any nonempty delta must advance `newState`. Empty deltas
may advance with `hasMoreChanges` true or false; a stable empty final page is
also valid. The engine can consume create/destroy activity without a net delta,
so consumers must not stop merely because all three lists are empty. Separate
calls are not an atomic snapshot. `cannotCalculateChanges` requires an explicit
consumer resync decision; permission and storage errors remain distinct safe
errors through the existing method caller.

`MailChanges` remains the Email/Thread result type. `MailboxChanges` additionally
requires `updatedProperties`, preserving null or a unique array of `totalEmails`,
`unreadEmails`, `totalThreads`, `unreadThreads`, including an empty array. This is
a native typed metadata policy. The current journal returns null because it
cannot prove only count fields changed. Email/Thread DTOs do not invent that
Mailbox field; raw calls retain extension fields.

Method advertisement and existing standard Mail/preview capability negotiation
remain authoritative. There is no new SDK feature gate, second transport,
registry, cursor store or automatic request. The concrete `changes.ts` owns the
shared DTOs and guards and is composed into the existing mail factory, preserving
its public methods and type exports. No UI, history retention, SSE writer,
provider send, schema or standard Mail conformance claim follows from this change.

Owning fixtures cover all three methods, UTF-8/state and UUID preflight, explicit
default limits, account/cursor/progress binding, lifecycle overlaps, bounded
complete entries, native duplicates, Mailbox metadata, method/call-ID binding,
finite errors and capability selection. Actual SDK/S3 qualification is pending
the independently reviewed engine handoff; unit fixtures are not that claim.

The committed `pnpm test:mail-changes` journey is prepared but not yet executed.
After reviewed engine handoff it requires discovery limits before preparing any
folders/messages, uses only a fresh synthetic tenant, checks atomic checkpoint
pages and advancing cancellation, import/set/copy/Get/SSE cursor compatibility,
read-only/revoked/restored access, and unchanged raw bytes/states around reads.
Its `finally` disables only its new tenant. It performs no submission or maintenance.

The first actual attempt stopped on a test-only assumption that Archive was a
default folder. Its fresh tenant was disabled in finally; no folders/uploads/mail
were prepared. The corrected fixture uses its newly created A folder alongside
Inbox for the same unsplittable two-folder checkpoint assertion. Engine and SDK
runtime are unchanged; the failed log is retained and a distinct rerun is pending.
