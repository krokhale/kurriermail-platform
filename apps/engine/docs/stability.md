# Local lifecycle stability evidence

The short real-TLS protocol suites cover discrete correctness and failure cases. `tests/soak.py` adds elapsed-time evidence using its own disposable profile/accounts and optional isolated S3 namespace; it does not use native Mail accounts or production resources.

```sh
python tests/soak.py --binary target/debug/mail-engine --cert /path/to/local-leaf.pem --key /path/to/private-key.pem --ca /path/to/trusted-root.pem --s3-profile /path/to/private-local-fixture.json --seconds 5400 --interval 30 --report /private/owned-directory/soak-result.json
```

The optional test SDK requirements are the same as the S3 protocol suite. The report path must be new; it contains safe counts, elapsed time, binary/runtime-source hashes and failure phase, not account passwords or message content. The exact requested and achieved durations matter. Default independent idle renewal is 1,500 seconds; the server IDLE window is 1,740 seconds. A short run with an accelerated `--idle-renew-seconds` exercises the harness branch but is not evidence of a real 25-minute idle session.

The loop keeps IMAP connections alive, watches real append notifications, checks exact bytes/UID frontier/flags and cross-account denial, captures SMTP receipts, periodically injects a storage outage, verifies snapshots and reconnects after killing/restarting only its owned server. A successful result verifies retained capture bytes/reply journal and cleans only its disposable namespace/profile. No cloud traffic or public listener is involved.

Keep native Apple Mail proof separate: the native test accounts have verified TLS, exact attachment downloads, drafts/flags/refresh and local captured submissions. A deliberate dropped success reply caused a visible send error; retrying the same local server retained a second receipt. Native retry changed Date and Message-ID while preserving decoded body. Three normal S3 sends and one normal filesystem send each produced one observed DATA transaction and one receipt. This bounds current behavior without inventing the trigger of #7's old uninstrumented pair.

The soak is not a load benchmark, protocol certification, power-loss/disk-loss test, multi-node deployment, security review or evidence of provider/recipient delivery. Native demos remain available separately on their normal ports. Production requires the explicit application, delivery, security and recovery gates in the project roadmap.

A defensive multipart-depth probe found that the old post-parse depth check did not protect mailparse recursion: a 1,024-level synthetic message aborted a disposable server. Issue #11 adds an iterative preflight before recursive parsing and preserves raw/header retrieval while structured parsing fails safely. The first long run was stopped for this corrective build and is not counted as a pass. The final run must identify the corrected binary/source hashes.

## Completed corrected-build run

The corrected build at source `badcacd58d8d5982891b312ebc122e916599ffe1` completed the requested 5,400 seconds in 5,401.65 seconds. Binary SHA-256: `d81a04c8d0ba48e7517458db419b198dc1b5516193b1b46cd484db0442b7420a`.

| Observed result | Count |
| --- | ---: |
| Lifecycle cycles | 179 |
| Exact message fetches | 359 |
| Captured SMTP transactions | 35 |
| Recovered storage outages | 29 |
| Owned server restarts | 2 |
| Long IDLE renewals | 3 |
| Verified snapshots | 8 |

The report status is `passed`, and disposable run-owned resources were cleaned. The private local evidence receipt is `soak-90min-corrected.json`; it records per-source hashes as well as binary provenance. This result was recovered after the interrupted author session, not rerun for the documentation update. The interrupted earlier run remains excluded.

Separate corrected-build native evidence confirms a freshly rendered and byte-exact downloaded 2,048-byte attachment. Explicit File → Save, reopen, edit and save preserved one active edited Draft (UID 2) and the previous deleted Draft (UID 1). A fast initial close remains unconfirmed. These checks use synthetic accounts and establish neither external delivery nor Kurrier integration.

## Compatibility-build run

The compatibility build completed 1800 requested seconds in 1802.88 seconds: 60 cycles, 120 exact message fetches, 12 captured transactions, 10 recovered storage outages, 1 owned-server restart, 1 real long-IDLE renewal and 3 verified snapshots. Report status passed; disposable run-owned resources cleaned.

Runtime source: `4f1694f86d272f78edd86cdf665d5989f47b04d8`; binary SHA-256: `1e3a470e929ea89392e091162c908fb5772e00c86d541aea4a74ec7eb565a0ed`. The private receipt `compatibility-30min.json` records source hashes. This run belongs to #12 and follows the protocol/native compatibility changes; the previous 90-minute run above belongs to its original source. Native offline changes, Trash/restore and two thousand-message folders are separate [client evidence](client-compatibility.md).

## Current mixed mail/DAV pilot run

The merged receipt/recovery runtime from main `c9bdd2a` passed the [representative pilot drill](uncertain-smtp-pilot.md) on both filesystem and local S3. The uninterrupted workload lasted **1802.879 / 1803.003 seconds**, respectively, after seeding 1,000 messages and a 2 MiB attachment. Three shared-mailbox IMAP actors ran with SMTP, Calendar and Contacts traffic in the same engine process.

Filesystem / S3 completed **100 / 99 cycles**, each with **33 accepted submissions and 33 exact Sent copies**, **16 lost-reply repairs without resubmission**, a real 25-minute IDLE renewal, one forced restart and two checksummed backup/restore drills. The S3 run also recovered **14 storage outages**. Final inventory/hash/flag/receipt checks and restored TLS services passed. Sampled peak engine RSS was **56736 / 57296 KiB**, with **20 descriptors** in either run. These are bounded workload observations, not a load benchmark.

Binary SHA-256: `6a9a7ec61b830e2eb3b4818863801f0ebacf0259db3d7360807f28eeb7228834`. The [committed evidence receipt](evidence/uncertain-smtp-pilot-2026-12-18.json) identifies frozen runtime/harness fingerprints, timings, log/report checksums and owned cleanup. The runtime is unchanged from merged PR #25; the new harness and protocol cases are separately fingerprinted. Preliminary interrupted runs and accelerated smokes do not contribute to duration evidence. Native controls were unavailable, so this adds no new native-client behavior claim. Retained native data/credentials were unchanged and the temporary awake hold was removed.
