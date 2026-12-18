# Client compatibility milestone

The subsequent [multi-client qualification](multi-client-compatibility.md) tracks Apple Mail, Thunderbird and Outlook against ten documented cases, including the Outlook multipart fix and reproduced Thunderbird sudden-outage limitation and verified explicit-offline workflow.

Selected scope: #12, before Kurrier/SES integration. The target is reliable everyday IMAP4rev1 use in Apple Mail, with representative authenticated SMTP submission to local capture. This remains a synthetic local development service, not approval to replace a live mailbox.

## Changes

- Hierarchical LIST distinguishes real children, leaf folders and nonselectable parents. CREATE accepts a trailing delimiter and creates missing parents. RENAME moves descendants transactionally and rejects collisions/self-descendant destinations. INBOX retains its special rename behavior.
- Modified UTF-7 wire names retain exact spelling/case, including encoded international names, supplementary Unicode characters and `&-`. CREATE/RENAME validate the encoding; the engine stores protocol names rather than silently changing existing storage names to UTF-8. No Unicode-normalization equivalence is assumed.
- Subscriptions have independent durable records. Delete/rename does not lose old subscriptions; clients explicitly unsubscribe unwanted names. Existing folder flags migrate once, and backup/restore accepts both table sets.
- message/rfc822 section navigation distinguishes the attachment wrapper's MIME header from the embedded message's HEADER/TEXT. Numeric descent, nested attached messages, filtered headers, missing sections and partial bytes are covered. Original bytes remain authoritative.
- EXAMINE neither consumes Recent state nor marks fetched messages Seen. Read-only permanent flags are advertised as empty.
- UIDPLUS returns committed APPENDUID/COPYUID mappings, including MOVE mappings before expunge notifications. UID EXPUNGE only deletes the named UIDs with Deleted set, leaving another client's deletions untouched. Empty copies do not invent mappings.
- Sequence-number COPY/MOVE uses the client's existing view when another session expunges messages; UID commands use stable UIDs. Selected folders are checked by mailbox and UIDVALIDITY so deletion/recreation requires a new selection before touching the new mailbox instance.

## Independent verification

The real-TLS Python suite exercises both filesystem and local S3-compatible blobs. Added cases cover hierarchy/collisions, international names and subscriptions, nested attached emails, read-only Recent/Seen behavior, disconnected reconciliation, SMTP RSET/session reuse/multiple recipients/8-bit and dot transparency, UIDPLUS, concurrent sequence targeting and deleted/recreated folders.

A representative mailbox case appends 1,000 small messages, fetches all UID/flag/size metadata, changes flags, appends and downloads a byte-exact 2 MiB attachment, reconnects, and checks UIDVALIDITY/UIDNEXT and unread state. This is a bounded correctness case, not a capacity benchmark or memory/latency guarantee. Both standard suites also retain restart, storage-failure and snapshot regressions.

Raw eight-bit IMAP literals are covered. Literal8/BINARY, SMTPUTF8 and other unadvertised extensions are not implied by that test. Independent protocol clients are separate implementations, not an independent reviewer or proof of every Apple Mail path.

## Native and elapsed-time evidence

Implementation/native source: `4f1694f86d272f78edd86cdf665d5989f47b04d8`. Author-run checks from the feature checkout passed: build, formatting, Clippy, 14 Rust tests, 34 filesystem protocol cases (four S3-only skips) and all 38 local S3 cases. The filesystem suite took 20.604 seconds; S3 took 28.525 seconds. These are local synthetic checks, not CI or an independent reviewer.

Native Apple Mail on that build verified:

- Create/open an international child folder, rename its parent and retain the child.
- Open an embedded forwarded message and download its inner 4,096-byte attachment byte-exact; move the original email and persist its flag without changing the original message bytes.
- Explicitly save/reopen/edit a Unicode draft; Send produces one new local capture and one Sent copy with matching edited content/Message-ID, and leaves no active draft behind.
- Queue unread/unflag changes while only the S3 demo server is stopped. Original server flags remain unchanged during the outage; after restart those queued changes reach the correct message, and Mail renders a fresh message added while disconnected.
- Load a 1,000-message folder, navigate/render messages from several positions, and observe/render live arrival 1,001. A second fresh 1,000-message folder filled incrementally and allowed actual row selection/rendering during and after synchronization.
- Delete synthetic UID 975 to recoverable Trash and restore it. Original bytes/UIDVALIDITY stay intact, the restored membership gets UID 1001, and UIDNEXT becomes 1002. No permanent Trash purge was performed.

The first large-folder navigation attempt against the generic table control timed out twice in UI automation. Mail was not restarted. Independent authentication/selection/single fetch passed in 0.287 seconds; a separate 1,000-message metadata fetch took 0.011 seconds and header/envelope/bodystructure fetch took 1.561 seconds. Later actual row selection, scrolling, live arrival and the fresh-folder repeat succeeded without timeouts. The initial cause is unclassified; do not erase the observation or turn these orchestration timings into a UI-latency/capacity guarantee. Read-only stack samples found both processes idle when sampled.

A consistent snapshot of the retained native synthetic S3 profile restored to a new private filesystem profile with all seven metadata table contents equal and all 2,022 referenced objects byte-verified. Counts at that snapshot: 2,014 message memberships, nine submissions, six reply journals (older captures remain legacy), nine folders and nine subscription names. Subsequent Trash/restore changes are separate evidence, not part of that snapshot.

Evidence receipts/screenshots remain private and outside Git: `compatibility-native-proof.json`, `compatibility-native-submission-proof.json`, `compatibility-native-reconnect-proof.json`, `compatibility-native-scale-proof.json`, `compatibility-native-trash-proof.json` and `compatibility-native-recovery-proof.json`. The existing seven filesystem and eleven S3 message records were preserved when upgrading the native demos before adding the new fixtures. Personal accounts and system trust were preserved.

The compatibility build completed 1800 requested seconds in 1802.88 seconds: 60 cycles, 120 exact message fetches, 12 captured transactions, 10 recovered storage outages, 1 owned-server restart, 1 real long-IDLE renewal and 3 verified snapshots. Report status passed; disposable run-owned resources cleaned. Runtime source: `4f1694f86d272f78edd86cdf665d5989f47b04d8`. Binary SHA-256: `1e3a470e929ea89392e091162c908fb5772e00c86d541aea4a74ec7eb565a0ed`. The private `compatibility-30min.json` receipt retains per-source hashes. The earlier 90-minute result remains attributed to its older source and is not substituted for this run.

## Remaining release limits

CONDSTORE/QRESYNC, IMAP4rev2, compression, quotas and namespace extensions remain unadvertised. OAuth/STARTTLS and a public listener are outside the local implicit-TLS profile. Broader real-client/offline testing, unusual MIME samples, sustained capacity and operational recovery remain release work. Native observations must distinguish successful saves/downloads from cached display or unconfirmed quick-close drafts.

SMTP still captures `.test` submissions locally. No outbound provider, delivery guarantee, Kurrier adapter, shared mailbox grants or migration is introduced by this milestone. Retain the current production mail system until separately verified integration and rollout work.

## Protocol references

- [RFC 3501](https://www.rfc-editor.org/rfc/rfc3501.html), sections 5.1.3, 6.3.3–6.3.9 and 6.4.5: wire names, hierarchy/subscriptions and section numbering.
- [RFC 4315](https://www.rfc-editor.org/rfc/rfc4315.html): UIDPLUS mappings and selective UID EXPUNGE.
- [RFC 6851](https://www.rfc-editor.org/rfc/rfc6851.html): MOVE UID mapping and expunge behavior.
