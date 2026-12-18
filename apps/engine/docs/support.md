# Prototype support and boundaries

The server advertises the IMAP4rev1 baseline for client interoperability, not rev2. This is a development implementation with representative protocol and Apple Mail evidence; it is not a protocol certification or a hosted release.

| Area | Implemented / tested local behavior | Remaining limits |
| --- | --- | --- |
| Transport/auth | Implicit TLS, LOGIN and SASL PLAIN, scoped synthetic accounts, Argon2id, bounded authentication work | No STARTTLS listener, OAuth or service API; local whole-principal revocation is implemented, not a device/workspace credential workflow; no public listeners |
| Mailbox core | Persistent UIDVALIDITY/UIDNEXT; append, copy, move, flags, expunge; transaction-scoped reads; persistent hierarchy subscriptions and mailbox-identity checks | Single process/SQLite; no shared grants, retention policy, quotas or distributed leases |
| Commands | CAPABILITY, NOOP, LOGOUT, LOGIN/AUTHENTICATE; SELECT/EXAMINE; CREATE/DELETE/RENAME; SUBSCRIBE/UNSUBSCRIBE; LIST/LSUB/STATUS; APPEND/CHECK/CLOSE/EXPUNGE; SEARCH/FETCH/STORE/COPY/UID | Hierarchy, modified UTF-7 round trips and rename/subscription cases have regression coverage; broader RFC conformance and multi-client interoperability remain ongoing |
| Optional capabilities | IDLE, MOVE, UNSELECT, SASL-IR, LITERAL+ and UIDPLUS have implemented handlers; selected concurrency/literal cases covered | CONDSTORE/QRESYNC, compression, QUOTA, NAMESPACE and IMAP4rev2 are not advertised |
| MIME | Exact original bytes, common multipart structure, envelope, header selection, body sections, partial reads, attachment retrieval and decoded BODY/TEXT search | Structured parsing rejects depth >30, >512 parts, >64 KiB/1,024-line headers or >64 MiB shape work before recursion. Raw bytes remain available; nested message/rfc822 numbering, wrapper MIME, embedded headers/text, filtered headers and partial sections have independent tests; unusual malformed/provider MIME remains ongoing |
| Concurrency | Transactional UID allocation, atomic flag changes, per-session sequence mapping and IDLE append/flag/expunge updates | No multi-instance claims or large-mailbox notification/throughput benchmarks |
| SMTP | TLS, PLAIN/LOGIN, EHLO/MAIL/RCPT/DATA/RSET/NOOP/QUIT; authorized envelope sender; synthetic recipient capture | No Internet/SES delivery, provider feedback, submission idempotency or production header policy; native duplicate capture observed and tracked in #7 |
| Recovery/storage | Filesystem fsync/publication; configurable loopback S3-compatible blobs; checksum/readback before metadata commit; backend identity fence; outage and uncertain-PUT recovery tests | Private checksummed local snapshot/filesystem restore is tested; no live AWS, garbage collector, power-loss certification, offsite/encrypted DR or live migration proof |

## Limits

16 MiB per message/literal and 64 KiB command lines; initial command-complexity bound, timeouts and 64 total sessions. Password hashing is serialized to bound its memory. The prototype buffers bounded message bytes and runs synchronous object work through a four-operation blocking gate: full streaming, large-mailbox paging and cold/warm S3 costs are not yet established. No numerical production capacity or savings claim follows from these tests.

## Evidence discipline

Record exact source revision, actual commands, failures and recovery, native UI steps and independent-client checks in the owning issue/PR. Keep screenshots outside Git and use only synthetic data. Local SMTP capture, provider acceptance, recipient delivery and inbox placement are distinct states. A UI Sent copy alone does not prove any external delivery.

See [client compatibility evidence](client-compatibility.md) for the current targeted client milestone and its limits, the [multi-client matrix](multi-client-compatibility.md) for newer native tests, and the [separate client limitations](client-limitations.md) before assessing daily-use readiness. The [mail failure/recovery batch](mail-failure-recovery.md) and [internal-pilot gates](internal-pilot-readiness.md) record the current hardening milestone.

Standalone CalDAV/CardDAV is implemented with private/shared collections and explicit grants. See its separate [support matrix and native evidence](dav.md) for exact capabilities, setup and remaining RFC/scheduling limits. DAV grants do not implement shared mailboxes.

[Uncertain-reply and mixed-workload qualification](uncertain-smtp-pilot.md) records independent recovery cases for written/pending/uncertain captures and the selected local engineering-pilot envelope. Its independent clients are distinct from native application qualification.
