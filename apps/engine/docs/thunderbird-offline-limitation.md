# Thunderbird unexpected-outage flag limitation

Recorded separately at the maintainer’s request after merged PR #18. This record concerns native Thunderbird 162.0 on macOS 27.3 using trusted implicit TLS. It does not block continuing the other [multi-client compatibility cases](multi-client-compatibility.md), and it is not evidence that every offline workflow fails.

## Reproduction and comparison

On Thunderbird 162.0, with the owned mail server stopped while the application still reported online, marking one cached message unread appeared locally but reverted after reconnect. A second bounded run used a star instead, eliminating unread-display timing as a sufficient explanation: the local star also reverted. Outlook replayed a flag in the first run and an unflag in the second to the correct different UID. Independent snapshots verified server flags stayed unchanged during each outage. After recovery, a fresh **online** Thunderbird star write persisted correctly.

A separate native account reproduced the same sudden-outage star reversion against official Dovecot **2.4.5 (0cbb641)**. Its advertised authenticated capabilities were restricted to the exact mail-engine base set: `IMAP4rev1 AUTH=PLAIN SASL-IR IDLE MOVE UNSELECT LITERAL+ UIDPLUS`, excluding CONDSTORE/QRESYNC. The reference container was killed abruptly, restarted with its data intact, and checked with independent verified-TLS IMAP reads. Image digest: `sha256:2564985c2ab4ed7e6390256ce6ecbe771c9a346241bc9e56f7d10585c7b51aa4`; setup follows the [official Dovecot image documentation](https://doc.dovecot.org/main/installation/docker.html). This is a reference-server comparison, separate from the upstream test suites that were not run.

Then Thunderbird’s explicit **File → Offline → Work Offline** workflow was tested against both servers. A star was queued in each synthetic account. Independent IMAP reads confirmed neither server changed while the client was offline. On returning online, both stars reached the correct UIDs; Outlook and Apple Mail also displayed the engine message’s replayed flag. Thunderbird was left online. The temporary reference client configuration was removed with message-data deletion unchecked, and the owned reference server was stopped with synthetic data retained for reproduction.

The comparison suggests a Thunderbird outage/replay-path limitation rather than a failure unique to mail-engine; it does not establish the exact upstream cause. Explicit Work Offline is the tested workflow for deliberate disconnected edits. Unexpected server loss while the client still reports online can lose the local flag change, so preserve these failed receipts and disclose this limitation in daily-use readiness. No server workaround or universally safe client retry behavior is claimed.


## Evidence and follow-up

Private receipts: mail-engine `offline-multi-client.json`, `offline-multi-client-repeat.json` and `thunderbird-online-flag-control.json`; Dovecot `sudden-outage-proof.json`; successful supported workflow `thunderbird-explicit-offline.json`. Failed results remain intact alongside passing controls. All accounts, messages and reference data were synthetic; no public listener or external delivery was involved.

For further diagnosis, collect a redacted command/outcome trace and compare unexpected disconnect timing with explicit offline replay on another Thunderbird build. Do not claim a specific upstream defect or add a server data rewrite based only on the current observations. QRESYNC/CONDSTORE implementation and provider integration are independent scope.

The later [native conflict/queue batch](native-conflicts-offline-contacts.md) extends explicit-offline evidence to a complete queue held over five minutes during a 456-second server outage, including a peer move before reconnect. It does not replace or reverse the failed unexpected-outage cases above.
