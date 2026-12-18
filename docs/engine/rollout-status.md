# Hosted engine rollout status

The PostgreSQL hosted runtime is a verified local integration preview. It is not
the already-qualified standalone SQLite native-client profile. Do not combine
their evidence into a production or cross-client parity claim.

| Area | Current evidence | Remaining gate |
| --- | --- | --- |
| Accounts and grants | Real PG, SDK, independent source review; explicit shared-account and per-address access, atomic removal/rejoin | Production Auth/key lifecycle and operational configuration |
| Mail API | Exact raw bytes, immutable IDs, shared flags/folders, durable changes, expiring hints | Full JMAP mandatory behavior, search/thread grouping/attachment-part APIs as selected |
| Contacts/Calendar | Canonical RFC bytes, independent collection grants, conditional edits, recurrence/DST/exceptions, SDK/browser checks | Native PG DAV adapter and broader selected editor capabilities |
| Compose/internal delivery | Immutable drafts, attachments, current Send-as, queue/Sent atomicity, Bcc removal, durable retry and recipient copies | Final-head independent review and application browser qualification |
| Native IMAP/SMTP/DAV | Imported standalone behavior and client evidence remain attributed to SQLite | Port adapters to the PG kernel and rerun Apple/Thunderbird/Outlook cases with shared users and revocation |
| Internet mail | No provider or Internet delivery is enabled | Domain ownership/readiness, selected provider adapter, feedback/retry/uncertain acceptance semantics and actual development transport checks |
| Hosting and recovery | Loopback HTTP/TLS fixture, additive migrations, application kill/restart with preserved data | Public-origin/listener/proxy configuration, persistent metadata deployment, backup/restore and operational recovery drill |

Development PostgreSQL uses disposable stores; application restart tests do not
qualify persistent-volume failure or production disaster recovery. Existing
filesystem/S3 blob interfaces are reusable, but selecting a production store and
moving backend identity require an explicit data migration/recovery plan.

PostgreSQL currently also stores a derived MIME projection in engine_emails.parsed,
including up to65,536 decoded UTF-8 body bytes per logical Email, in addition to
header/part metadata. Canonical raw MIME and attachment payloads remain in the
blob store, but the body cache can materially grow metadata storage. Copies in
different accounts have separate projections; shared users of one account share
the same Email row. Measure representative row/index sizes and read workloads
before claiming storage-scale readiness. On-demand decoding or an external
derived cache are options to evaluate, not implemented alternatives. The current
blob interface buffers bounded objects (maximum16MiB with concurrency gates);
streaming storage/attachment interfaces remain part of the target architecture.

An internal hosted pilot needs one coherent configured runtime: paid workspace
provisioning, explicit account assignments, verified users, actual receive/read/
draft/send/status/revoke journeys and observable recovery. Sent means the engine
accepted a submission attempt. Internal delivery means recipient mailbox commits;
neither implies acceptance by an Internet provider or delivery to an external user.

Native-client pilot access additionally needs the PG protocol ports. Until then,
the local web/SDK preview and standalone native development profile are separate
qualifications. No production deployment, main merge or live customer delivery is
authorized by these source changes. The PR report records exact current review,
browser evidence and any pending approval; transient machine/chat details stay
outside Git.

## Hosted conversation milestone

The subsequent [thread/reply preview](thread-reply-contract.md) adds account-scoped
reference-and-subject grouping, immutable IDs, Thread changes/SSE, collapsed query
results, reply/reply-all preparation and structured reply headers. Existing singleton
rows remain stable; ambiguous late bridges do not merge already published groups.
The [RFC coverage matrix](jmap-completeness.md) lists outstanding standard JMAP
work. This milestone adds no provider, Internet delivery or native protocol claim.
