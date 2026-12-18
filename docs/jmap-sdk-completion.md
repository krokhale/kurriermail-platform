# JMAP and SDK completion

Track this phase in [issue5](https://github.com/krokhale/kurriermail-platform/issues/5).
The existing hosted foundation remains a local development preview. The engine
lead owns the [RFC coverage matrix](engine/jmap-completeness.md) on the stacked
engine branch; its rows determine remaining work, not an SDK method count.

The first application checkpoint centralizes typed mailbox/message reads, query,
durable changes, import and guarded message updates in `@kurrier/engine`. Web
server actions authenticate the product session and pass the resulting actor;
the SDK signs delegated requests and the engine checks current permissions.
Compose and seeded mail use the same SDK. No application mail tables are added.

Mail and Submission capabilities are separate. The SDK selects capabilities per
method, allowing standard and preview methods to coexist without claiming that
standard Mail enables sending. Single-method helpers accept the first response
for their call ID because submission may append an implicit Email/set response.
They preserve safe method/item errors and never automatically retry writes.

The real SDK journey covers immutable draft replacement/replay, current Send-as,
internal queued-to-delivered processing, Bcc stripping, external-recipient rejection,
independent duplicate imports, guarded flag/membership changes, unchanged raw bytes,
Email/Mailbox changes and denial after grant revocation using an existing Session.
SDK fixtures additionally cover capability separation, partial import results,
expired-cursor/full-resync errors, malformed responses and private diagnostics.

Next checkpoints add the engine's reference-based conversations/reply contract,
conversation navigation and reply preparation, then remaining RFC operations.
SES/S3 is a subsequent isolated development integration tracked in
[issue6](https://github.com/krokhale/kurriermail-platform/issues/6). Internet sending,
native PostgreSQL protocol parity, conformance and production deployment are not
implied by the local SDK journey. Commits/PRs remain unmerged.
