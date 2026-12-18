# Local prototype architecture

Status: selected for an isolated development prototype, not a production architecture commitment.

## First boundary

One native Rust process owns IMAP, SMTP submission, optional HTTPS DAV, mailbox state and change notifications. All listeners bind to loopback and require TLS. DAV can also run alone for client testing. SMTP is a captured local submission transport: it cannot send to the Internet. All data is synthetic. Kurrier is not modified.

SQLite (WAL, foreign keys, synchronous FULL) is selected for transactional metadata in this single-process prototype. It avoids starting another database while we establish the protocol and crash semantics. PostgreSQL and horizontal ownership are evaluated separately before a hosted deployment; SQLite is not a claim of distributed safety.

Immutable SHA-256-addressed message blobs live behind a storage interface. The default adapter uses a private local filesystem directory; the second uses a configurable loopback S3-compatible endpoint (see [storage contract](storage.md)). Blob creation writes and fsyncs a temporary file, atomically publishes the final path, then commits the metadata reference. A crash before metadata commit can leave an orphan blob; it cannot expose a message whose bytes were never committed. No automatic deletion/garbage collection during the prototype. Metadata success is acknowledged only after blob publication, checksum-verified readback and SQLite commit. The local S3 fixture confirms API behavior, not provider replication or power-loss durability. S3 calls remain synchronous internally, isolated from connection workers by a four-operation blocking gate. Waiting work is bounded by the session limit; this is not full streaming.

## Prototype records

- principals: id UUID primary key, unique login, Argon2id password hash, active boolean.
- mailboxes: id UUID primary key, name, owner principal foreign key; credentials initially map to one owned mailbox. Cross-mailbox sharing is deferred and denied rather than inferred from identifiers.
- folders: id integer primary key, mailbox foreign key, name, UIDVALIDITY integer, UIDNEXT integer, subscribed boolean, unique(mailbox,name). UIDVALIDITY survives restart and changes only when a mailbox identity is deliberately replaced. UID allocation occurs in the append transaction; deleted UIDs are never reused.
- subscriptions: primary key (mailbox,name), independent of folder existence. Existing subscribed folder rows migrate once; deletion/rename does not silently unsubscribe a name. The old folder subscribed field remains for legacy compatibility.
- messages: id UUID primary key, folder foreign key, UID integer, blob SHA-256, byte size, internal date, flags JSON, recent boolean; unique(folder,UID). Copy creates a new mailbox membership/UID referencing the immutable bytes. Move commits the copy and deletion atomically.
- storage_configuration: one versioned backend identity per metadata instance; endpoint/bucket/namespace mismatch rejects startup rather than redirecting old messages. Credentials are not stored here.
- submission_replies: receipt foreign key, opaque session UUID and pending/written/uncertain transport outcome. Written is not client acknowledgement.
- submissions: id UUID primary key, sender principal, envelope sender and recipients, blob reference, state captured, timestamp. This is a local capture receipt, not SES acceptance or remote delivery.

An append uses a SQLite immediate transaction to allocate UID, insert membership and advance UIDNEXT. Copy/move, store and expunge use transactions and owner-scoped folder lookup. Default INBOX, Drafts, Sent, Trash and Junk folders are created for synthetic accounts. Future mailbox grants, receipts, quotas, durable change feed/outbox and provider submission states require explicit later schema work; they are not silently approximated by the local capture table.

Private local snapshot/restore now captures consistent metadata and every referenced blob. See [recovery contract](backup.md) for integrity checks, explicit new filesystem destination and production DR limits.

## Protocol implementation

Use imap-codec 1.0.0 (MIT OR Apache-2.0) for typed IMAP command decoding, including literal framing and sequence/search structures; it is not a mailbox backend. Use Tokio and rustls for bounded async connections and verified TLS, mailparse for MIME parsing, rusqlite for SQLite, Argon2id for credential hashes. The lockfile records actual resolved versions. No Dovecot/Stalwart code is copied. The project license remains a maintainer decision; private development does not choose a public license implicitly.

Target the IMAP4rev1 command baseline (RFC3501) with only tested optional extensions. RFC9051 is a reference for later rev2 support, not an advertised capability. The implementation/support matrix must record each command and extension as it becomes real. UIDPLUS now returns transactional APPENDUID/COPYUID mappings and supports selective UID EXPUNGE. The pinned imap-codec version lacks that command decoder; a small bounded extension parser uses its validated Tag and SequenceSet types. IDLE has concurrent notifications. Unsupported operations return explicit BAD/NO, never synthetic success. The prototype remains development-only until the mandatory baseline and client behavior are validated.

SMTP uses a bounded line/data state machine for EHLO, AUTH PLAIN/LOGIN over TLS, MAIL/RCPT/DATA, RSET, NOOP and QUIT. Dot unstuffing, envelope authorization, size limits and state transitions have integration coverage. Capture-only transport permits synthetic destinations but is not an Internet relay. Production SES retry/uncertain-acceptance semantics are deferred.

## Validation and resource limits

Use Python standard-library imaplib/smtplib as independent protocol clients against real TLS listeners, then Apple Mail with a dedicated account. Verify exact message bytes, attachment parts, flags/move/copy/expunge, UID stability, simultaneous sessions, malformed input, wrong credentials and restart persistence. The local TLS leaf is signed by the Mac's already trusted development CA; no private keys or account passwords enter Git or evidence.

Initial hard caps: loopback listeners only, at most 64 concurrent sessions, 16 MiB message/command literals, 64 KiB command lines, bounded read timeouts. A 16 MiB bounded message buffer is acceptable for this prototype and must be documented, not advertised as full streaming storage. S3 streaming/cold-read and large-mailbox efficiency have later acceptance tests. No content, addresses, passwords or protocol payloads in operational logs.

The implemented core and representative protocol baseline now have native Apple Mail evidence for filesystem and S3-compatible accounts. Remaining conformance and submission ambiguity work stays explicit in child issues. A functioning UI demo does not establish durability, interoperability or production readiness.

## References

- https://www.rfc-editor.org/rfc/rfc3501.html
- https://www.rfc-editor.org/rfc/rfc9051.html
- https://www.rfc-editor.org/rfc/rfc6409.html
- https://www.rfc-editor.org/rfc/rfc4954.html
- https://www.rfc-editor.org/rfc/rfc8314.html
- https://github.com/duesee/imap-codec
- https://github.com/duesee/imap-next (session-state alternative; not initially selected)
- https://github.com/dovecot/core/blob/main/COPYING
- https://github.com/stalwartlabs/stalwart

## Standalone DAV addition

The [DAV implementation/support matrix](dav.md) records separate calendar/address-book resources and explicit grants. Four tables (`dav_collections`, `dav_grants`, `dav_objects`, `dav_changes`) share the same metadata store and immutable blob adapter. Resource authorization, ETag conditions and durable change records are checked in the write transaction. This does not add shared-mailbox grants or import Kurrier policy. Principal deactivation is checked across protocols, including established HTTP requests, IMAP commands/IDLE and SMTP capture commits. The later workspace/device credential contract remains open.

DAV reports share a bounded occurrence evaluator with calendar queries. The existing rrule library generates nominal wall-clock candidates; the engine resolves timezone transitions and excludes nonexistent generated local times before applying COUNT. Embedded VTIMEZONE definitions override the system IANA definition when supplied. Raw blobs stay immutable and exact; data selectors/expansion and negotiated vCard representations are read-only transformations. Collection metadata uses namespaced XML properties; personal color/order/default-alarm preferences live in the additive `dav_grants.props` column, merged only into the requesting member’s view.
