# mail-engine

Hosted monorepo work starts with the [PostgreSQL/API development guide](../../docs/engine/README.md). The instructions and native results below describe the imported SQLite prototype; they do not establish hosted PostgreSQL protocol parity.

Independent Rust IMAP/SMTP/CalDAV/CardDAV service under development, with Kurrier Mail as its first planned application consumer. Native local checks cover Apple Mail, Calendar and Contacts, Thunderbird, and Outlook for Mac; see the multi-client qualification below. It is not a production replacement.

[Project roadmap](https://github.com/krokhale/mail-engine/issues/1) · [Architecture](docs/architecture.md) · [Current support and limits](docs/support.md) · [Client compatibility](docs/client-compatibility.md) · [Multi-client cases and qualification](docs/multi-client-compatibility.md) · [Native client limitations](docs/client-limitations.md) · [Storage](docs/storage.md) · [Backup/recovery](docs/backup.md) · [Dependencies](docs/dependencies.md) · [Kurrier integration](docs/kurrier-integration.md) · [DAV support/setup](docs/dav.md) · [DAV direction and business context](docs/dav-direction.md) · [Production gates](docs/production-readiness.md)

## What runs today

- Verified-TLS IMAP on loopback, isolated synthetic accounts, persistent SQLite mailbox metadata and immutable SHA-256 blobs through filesystem or configurable local S3-compatible adapters.
- Hierarchical/international folders, durable subscriptions, nested attached-message fetches, UIDPLUS, flags, search, concurrent IDLE notifications and restart persistence, with independent protocol regression tests.
- Standalone HTTPS CalDAV/CardDAV with private and explicitly shared collections, read/write/revoke grants, exact ICS/vCard storage, conditional edits, queries/multiget, durable sync/deletions and portable backup. Native recurring Calendar edits, offline reconciliation, DST/all-day behavior and Contacts edits are verified; see the [support matrix and setup](docs/dav.md) and [compatibility qualification](docs/dav-compatibility.md), including the known Apple DST gap difference.
- Authenticated SMTP submission into durable **local capture only**. It never sends mail to the Internet; recipients must be synthetic `.test` addresses. Apple Mail, Thunderbird and Outlook store independently verified Sent copies through IMAP.

Live AWS validation, public management APIs, SES transport, shared-mailbox grants, hosted quotas, distributed ownership, production disaster recovery and Dovecot migration are later work. Private local [snapshot/restore commands](docs/backup.md) are implemented for development recovery. Standalone [CalDAV/CardDAV storage and sync](docs/dav.md) is implemented before Kurrier/SES integration; broader DAV conformance, scheduling and provisioning policy remain open. No full Worker rewrite.

## Native local development

Prerequisites: the pinned Rust toolchain in rust-toolchain.toml, a native C compiler, Python 3 for independent integration tests, and a trusted local TLS certificate (for example, an already installed mkcert development CA). Build/test outputs and synthetic data are separate from production services.

```sh
cargo build --locked
mkdir -p .local/tls
mkcert -cert-file .local/tls/localhost.pem -key-file .local/tls/localhost-key.pem localhost 127.0.0.1 ::1
export MAIL_ENGINE_DATA="$PWD/.local/data"
export MAIL_ENGINE_TLS_CERT="$PWD/.local/tls/localhost.pem"
export MAIL_ENGINE_TLS_KEY="$PWD/.local/tls/localhost-key.pem"
python3 scripts/create-account.py target/debug/mail-engine demo@mail-engine.test
cargo run --locked -- serve
```

The account helper uses a hidden password prompt and sends it through stdin, never command arguments. Passwords must be 16–256 bytes. Keep local keys, credentials and databases outside Git. Installing a new development CA changes system trust; use the maintainer-approved local trust setup rather than disabling TLS verification.

Defaults: `127.0.0.1:19993` IMAP TLS and `127.0.0.1:14655` SMTP TLS. Override with MAIL_ENGINE_IMAP_ADDR / MAIL_ENGINE_SMTP_ADDR; the prototype rejects non-loopback addresses. In Apple Mail, add Other Mail Account, use localhost for both servers, turn automatic connection management off, set these ports, enable TLS/SSL and choose Password authentication for both connections. Disable Notes for test accounts. Keep existing personal accounts unchanged.

The SMTP authentication setting must actually read Password after saving; merely entering its username/password can leave it as None. A queued message is not evidence of submission: inspect durable local capture and the IMAP Sent copy.

`cargo run --locked -- append LOGIN FOLDER MESSAGE_FILE` accepts an existing synthetic account password on stdin. `cargo run --locked -- status` reports the local capture count. These are local administrative tools, not public application APIs.

## Verification

```sh
cargo test --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
python3 tests/protocol.py --binary target/debug/mail-engine --cert "$MAIL_ENGINE_TLS_CERT" --key "$MAIL_ENGINE_TLS_KEY" --ca /path/to/development-rootCA.pem
python3 tests/dav.py --binary target/debug/mail-engine --cert "$MAIL_ENGINE_TLS_CERT" --key "$MAIL_ENGINE_TLS_KEY" --ca /path/to/development-rootCA.pem
```

The Python suite starts/stops its own loopback server with a temporary data directory and synthetic credentials. It never uses an existing mailbox database. It exercises actual imaplib/smtplib TLS sessions, attachments, access denial, concurrency and SIGKILL/restart recovery. The optional [S3 suite](docs/storage.md#independent-testing) verifies actual object bytes through a separate SDK and injects storage failures. These tests do not prove provider durability, Internet delivery, universal client compatibility or production capacity.

The native S3-backed account rendered and downloaded a byte-exact attachment, and persisted a Sent copy. One Send also produced two identical local capture attempts; [#7](https://github.com/krokhale/mail-engine/issues/7) tracks diagnosis before any real outbound transport. SMTP has [durable per-session receipts and reply-state evidence](docs/submission.md), not exactly-once submission. Never equate Sent or capture with recipient delivery.

The corrected-build [90-minute lifecycle soak](docs/stability.md#completed-corrected-build-run) passed 179 cycles, including 29 recovered storage outages, two server restarts and eight verified snapshots. This is local durability evidence; Kurrier API integration and Internet transport remain pending.

## Project status

The maintainer controls merges and deployment. Source changes are published for review on feature branches. The project license is not yet selected; dependency licenses remain their respective upstream licenses. No Dovecot or Stalwart implementation code has been copied into this prototype.

For a locally captured message whose native Sent save failed, use the authenticated, preview-first [operator recovery procedure](docs/submission-recovery.md). It restores accepted bytes without SMTP resend and can move a specifically guarded leftover draft to recoverable Trash. See the [internal pilot gates](docs/internal-pilot-readiness.md) and [client limitations](docs/client-limitations.md).

The [uncertain-reply and mixed-workload pilot qualification](docs/uncertain-smtp-pilot.md) documents honest reply states, receipt-based repair and a reproducible mail/Calendar/Contacts soak with restart and portable restore. It defines the small local engineering-pilot envelope separately from native limitations and hosted deployment.
