# Creation references

The preview feature `creationReferences` accepts the RFC8620 request-level
createdIds map and collects successful creations across supported record types.
The full updated map is returned only if createdIds was supplied, including an
empty initial map. Initial maps contain at most1600 entries; keys/values use the
JMAP ASCII ID syntax and255-byte limit. Creation keys in supported mutations use
the same syntax. Reused names refer to the most recently successful creation.
Unknown request extension fields are ignored for forward compatibility.

Substitution is limited to typed ID fields: Mailbox.parentId, Email.mailboxIds,
EmailSubmission.emailId/identityId, supported update/destroy record keys and
mailboxIds patch paths. Submission onSuccessUpdateEmail keeps its local submission
creation keys while resolving supported mailbox references in patch values.
Mail addresses, subjects, bodies, ordinary names, MIME headers and opaque blob IDs
are never interpreted as creation references. Resolved-key collisions in Email
membership/update maps are rejected.
Every resulting resource relationship is checked by the same account/grant kernel;
client-supplied bindings confer no extra permissions.

Mailbox/set orders parent-dependent creates before children, regardless of JSON key
order, within one existing transaction. Unresolved/cyclic parents are per-item
invalidProperties; independent valid creates still proceed. A requested create also
destroyed via its creation name returns willDestroy. Successful new bindings are
published to later method calls only after commit; infrastructure failure rolls
back folders, UIDs, states, audit and the externally returned bindings together.

Ordinary Email/import/set and custom draft/submission mutation semantics remain
as documented. Missing creation references in typed UUID-only draft/submission
arguments currently return invalidArguments during validation rather than a full
standard per-item invalidProperties result. Broader RFC /set property/error and
same-call MIME creation semantics remain incomplete; this extension does not turn
the preview into standard JMAP Mail/submission. Read/query argument IDs are not
rewritten; use result references to feed query/get pipelines.

Acceptance includes parent ordering, cycles/missing parents, willDestroy, initial
and reused maps, cross-call import/update and draft/send, unchanged raw content,
foreign-account denial and binding publication/rollback. See the
[coverage matrix](jmap-completeness.md) for the complete remaining surface.

[Exact-source evidence](evidence-creation-2026-12-18.json) records61 PostgreSQL
HTTP and61 verified-TLS cases,37 Rust tests and warnings-denied Clippy. The forced
parent/child audit failure publishes no creation bindings and rolls back all state.
