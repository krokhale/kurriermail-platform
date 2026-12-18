# Dependency assessment

Resolved direct dependency versions and upstream-declared license expressions from the locked native Cargo graph. This records package metadata, not a selection of the new project’s license or a conclusion about release obligations. No Dovecot/Stalwart code is copied.

| Dependency | Version | Upstream license |
| --- | --- | --- |
| anyhow | 1.0.105 | MIT OR Apache-2.0 |
| argon2 | 0.5.3 | MIT OR Apache-2.0 |
| base64 | 0.22.1 | MIT OR Apache-2.0 |
| chrono | 0.4.46 | MIT OR Apache-2.0 |
| hyper | 1.13.1 | MIT |
| hyper-util | 0.1.22 | MIT |
| http-body-util | 0.1.5 | MIT |
| roxmltree | 0.21.1 | MIT OR Apache-2.0 |
| ical | 0.11.0 | Apache-2.0 (upstream LICENSE file) |
| rrule | 0.14.0 | MIT OR Apache-2.0 |
| chrono-tz | 0.10.4 | MIT OR Apache-2.0 |
| percent-encoding | 2.3.2 | MIT OR Apache-2.0 |
| unicode-case-mapping | 1.0.0 | Apache-2.0 |
| unicode-normalization | 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| imap-codec | 1.0.0 | MIT OR Apache-2.0 |
| libc | 0.2.191 | MIT OR Apache-2.0 |
| mailparse | 0.16.1 | 0BSD |
| rand | 0.8.8 | MIT OR Apache-2.0 |
| rusqlite | 0.37.0 | MIT |
| rust-s3 | 0.37.2 | MIT |
| rustls-pemfile | 2.2.0 | Apache-2.0 OR ISC OR MIT |
| serde | 1.0.230 | MIT OR Apache-2.0 |
| serde_json | 1.0.157 | MIT OR Apache-2.0 |
| sha2 | 0.10.9 | MIT OR Apache-2.0 |
| tempfile | 3.27.0 | MIT OR Apache-2.0 |
| tokio | 1.54.2 | MIT |
| tokio-rustls | 0.26.6 | MIT OR Apache-2.0 |
| tracing | 0.1.45 | MIT |
| tracing-subscriber | 0.3.24 | MIT |
| url | 2.5.9 | MIT OR Apache-2.0 |
| uuid | 1.29.3 | Apache-2.0 OR MIT |

imap-codec supplies command parsing/types, not mailbox semantics. The service owns transactional UID state, authorization, persistence and notifications. imap-next was considered as a session-state alternative; the initial adapter directly uses the codec. mailparse supplies MIME parsing, with additional engine section/byte handling and explicit nesting/conformance limits. Tokio/rustls handles transport; the current default AWS-LC provider replaces the deprecated ring configuration observed in the first compile.

Before distributing a release, inventory transitive dependency notices and resolve the project license with the maintainer. Dovecot/Stalwart are reference candidates; deeper upstream source comparisons remain research work, not evidence for this prototype’s correctness.

rust-s3 0.37.2 supplies the development S3 HTTP/signing client with explicit credentials and sync-rustls-tls, without ambient credential discovery. The engine adds namespace/endpoint restrictions, bounded reads and checksum/readback verification; it does not infer durability from an SDK success. Python boto3 is an optional independent test client, not a product dependency.

The rusqlite backup feature supplies consistent database snapshots; libc is used only for atomic no-overwrite publication primitives. macOS execution is verified; Linux publication still needs host-specific runtime evidence.

MIME safety: mailparse 0.16.1 recursive parsing has no caller-supplied depth limit. An iterative engine preflight now bounds part/header/depth/work before invoking it, intentionally matching its line-prefix delimiter traversal; raw/header-only retrieval bypasses recursive MIME parsing. The selected upstream source is https://docs.rs/mailparse/0.16.1/src/mailparse/lib.rs.html (installed locked source was inspected). No claim of full parser security follows from this guard.

DAV uses [hyper](https://docs.rs/hyper/1.13.1/hyper/), [roxmltree](https://docs.rs/roxmltree/0.21.1/roxmltree/), [ical](https://docs.rs/ical/0.11.0/ical/), [rrule](https://docs.rs/rrule/0.14.0/rrule/) and chrono-tz rather than copying a reference server. Their locked source/package metadata was inspected. Hyper supplies HTTP framing, not DAV semantics; ical supplies parsing, not complete semantic validation or exact-byte serialization. Engine preflight checks unfolded component matching and recursion bounds before parsing; recurrence and Unicode behavior have independent protocol tests. The native interoperability observations are dated evidence, not a library maintenance guarantee or complete conformance claim. No dependency security-remediation work was included in this milestone.

The daily-use DAV extension adds no dependencies or lockfile changes. It retains rrule for rule grammar/calendar arithmetic and resolves nominal wall-clock candidates in the engine before applying COUNT. This corrects the observed nonexistent-time/count behavior of direct timezone-aware iteration; generated DST-gap candidates are skipped rather than shifted. Existing ical parsing also feeds bounded read-only projections and common vCard conversions. See [compatibility qualification](dav-compatibility.md) for independent and native evidence, including the separate Apple Calendar DST-gap behavior.
