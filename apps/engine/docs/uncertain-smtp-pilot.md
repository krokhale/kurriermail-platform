# Uncertain SMTP replies and a representative local pilot drill

This batch qualifies the merged receipt/recovery runtime from main `c9bdd2a` with new independent tests. It changes no Rust runtime behavior. SMTP remains synthetic local capture: an accepted receipt establishes retained bytes, not Internet delivery. Native client limitations and qualification gaps stay in [their own record](native-send-limitations.md).

## Acceptance and acknowledgement are different observations

[RFC 5321 §4.5.3.2.6](https://www.rfc-editor.org/rfc/rfc5321.html#section-4.5.3.2.6) describes the duplicate risk when a client times out waiting for final DATA success. The engine cannot infer what a remote client saw from a successful local write. Nor can an operator infer rejection from a missing acknowledgement. Existing [reply states](submission.md) retain that uncertainty.

New verified-TLS regressions exercise the actual service and authenticated recovery CLI:

| Case | Fault and observation | Verified outcome after kill/restart |
| --- | --- | --- |
| 51: downstream reply loss | The proxy receives the accepted DATA `250` and closes before relaying it. The client observes disconnection; the server journal says `written`. | Preview preserves `written`; apply restores the exact accepted Sent bytes and retires only the guarded draft. Repeat is a no-op; the original single receipt is unchanged. |
| 52: reply journal failure | A disposable SQLite trigger rejects the post-reply journal update. The client receives `250` and a subsequent successful NOOP. | The capture remains honestly `pending`, including after repair. One exact Sent copy, no target draft and no new accepted attempt. The trigger is removed before restart. |
| 53: failed transport write | A controlled local S3 read gate holds the transaction before commit. After sending complete DATA, the client resets TCP; releasing the gate allows capture to commit before the reply write fails. | The durable state becomes `uncertain`. Restart/recovery retains that state and exact bytes without resubmission. The object gate is always released. This case needs the local S3 fixture. |

The complete protocol suite passes **48 filesystem cases with six S3-only skips**, and **all 54 local-S3 cases**. These observations cover disconnect/write-failure ambiguity and a journal fault. They do not qualify native clients' timeout durations, automatic resend policy or delayed final-reply UI. The existing deliberate-resend case continues to retain separate accepted attempts: recovery does not introduce content or Message-ID deduplication.

## Reproducible mixed workload

`tests/pilot_soak.py` uses the same disposable-profile/TLS fixture as `tests/protocol.py`. Each backend gets its own account data, ports and, for S3, uniquely scoped object namespace. One engine process serves IMAP, SMTP, CalDAV and CardDAV. It leaves retained native-client profiles and credentials untouched.

```sh
python3 tests/pilot_soak.py \
  --binary target/debug/mail-engine \
  --cert /path/to/local-leaf.pem --key /path/to/private-key.pem \
  --ca /path/to/trusted-root.pem \
  --seconds 1800 --interval 15 --seed-messages 1000 \
  --attachment-bytes 2097152 --idle-renew-seconds 1500 \
  --restart-after-seconds 1650 \
  --report /private/owned-directory/pilot-filesystem.json
```

Add `--s3-profile /path/to/private-local-fixture.json` for the local S3 adapter, with the [optional independent SDK](storage.md#independent-testing) installed. The report path must be new. Reports contain counts, fingerprints, elapsed times and failure locations, not credentials or message bodies. A short run with accelerated timers is a harness smoke only; it cannot establish real long-IDLE behavior.

The selected engineering-pilot envelope is deliberately small: 1,000 seeded Unicode messages plus a 2 MiB attachment, three simultaneous clients using one mailbox principal, a second denied principal, and one independent idle session. The workload clock starts after seeding. A 15-second interval is pacing between operations, not a throughput target. Each cycle appends and observes mail through IDLE, reads exact bytes, checks flags and isolation, and updates one recurring calendar object and one dated Unicode contact. Conditional stale DAV writes must return `412`; deleted events must return `404`; recurring expansion is checked periodically. Every third cycle captures a message and every sixth deliberately loses success, then performs preview/apply/repeat recovery without another SMTP transaction. Every fifth cycle races a stale UID flag operation against a peer MOVE. The S3 run also injects failed append storage outages.

The separate long-IDLE session is renewed only after at least 1,500 actual seconds. The server is killed/restarted after 1,650 seconds, then reauthenticated clients verify stable UIDVALIDITY and retained bytes. The workload closes its own clients before SIGKILL; this checks durable settled state rather than interrupting an in-flight write. Recovery-journal replay must remain a no-op. The retained 2 MiB attachment is read again after restart and from restored clones.

At approximately nine minutes and after the workload, the harness creates a consistent backup, verifies every object checksum and restores a filesystem clone. All metadata table fingerprints must match, except the intentionally changed storage-backend configuration. The clone starts on fresh verified-TLS ports: IMAP reads, SMTP authentication/NOOP, DAV content, principal isolation and recovery-journal repeats are checked without creating new submissions. The live workload is paused during each snapshot/clone check; this is not concurrent-backup stress.

The final audit checks every expected INBOX/archive UID, blob hash and flag set; the submission/proxy receipt sets; exactly one byte-identical Seen Sent copy per accepted attempt; empty active Drafts; and repair-journal counts. Sampled engine RSS and open descriptors must stay below 512 MiB and 256 respectively. These guards and observed peaks establish only this workload's bounds, not a capacity promise or absence of leaks.

## Recorded results

Both final uninterrupted runs passed on 18 December 2026. Runtime binary SHA-256: `6a9a7ec61b830e2eb3b4818863801f0ebacf0259db3d7360807f28eeb7228834`. The [sanitized evidence receipt](evidence/uncertain-smtp-pilot-2026-12-18.json) records every runtime/harness source fingerprint, private log/report checksums, exact timings and cleanup.

| Observed result | Filesystem | Local S3 |
| --- | ---: | ---: |
| Actual workload seconds | 1802.879 | 1803.003 |
| Completed cycles | 100 | 99 |
| Accepted submissions / exact Sent copies | 33 | 33 |
| Lost-reply repairs without resend | 16 | 16 |
| Stale-UID mailbox races | 20 | 19 |
| Recovered storage outages | 0 | 14 |
| Owned service restarts | 1 | 1 |
| Verified restore drills | 2 | 2 |
| Final INBOX messages verified | 1081 | 1081 |
| Final archive messages verified | 20 | 19 |
| Sampled peak engine RSS, KiB | 56736 | 57296 |
| Sampled peak engine descriptors | 20 | 20 |

The real IDLE observations lasted 1502.228 and 1510.751 seconds. Restarts reached authenticated IMAP in 0.36 / 0.361 seconds, with persistence/replay checks complete in 5.792 / 5.956 seconds. Mid-run restores verified 1,044 objects each; final restores verified 1136 / 1135 objects. All clone metadata fingerprints and TLS checks passed. Every accepted submission matched one exact Sent copy, active Drafts were empty, and repair-journal replay stayed a no-op after restart and restoration.

Run-owned profiles/namespaces were cleaned, the temporary system-awake hold was removed, and retained native mailbox identities, accepted receipts, credentials and account-file fingerprints were unchanged. Interrupted preliminary runs and accelerated smoke runs are excluded from duration claims. No Rust runtime changes were made; the earlier Rust/DAV validation remains attributed to [PR #25](https://github.com/krokhale/mail-engine/pull/25), rather than reported as new execution here.

## Pilot decision and incident boundary

Use this evidence for a local, synthetic, operator-observed engineering pilot with the stated envelope and capture-only scope. A new host, provider or workload needs its own matching soak and restore drill. Multi-day native use and larger/concurrent conflict stress remain useful follow-up. Kurrier grants/provisioning and SES delivery are separate work.

For an ambiguous native Send, close the composer and pause further sends of that message. Inspect account-scoped accepted receipts, exact content and current Sent/Draft memberships. An identified capture can be restored using the [preview-first guarded procedure](submission-recovery.md); its reply state remains unchanged. If evidence cannot identify the accepted message or if multiple rewritten Sent copies exist, preserve the incident for review. Do not guess from a subject, Message-ID, visible Draft or empty Sent, and do not silently resend.

Stop the pilot workload for missing acknowledged bytes, checksum/UID/ownership divergence, unexplained extra accepted attempts, a failed restore or a resource guard violation. Preserve the receipt and snapshot before repair, compare untargeted memberships, and verify exact bytes and repeat no-ops after restart. A passing operator repair is distinct from automatic native recovery. Native application controls were unavailable during this batch, so no new Apple Mail/Thunderbird/Outlook uncertain-reply behavior is claimed.
