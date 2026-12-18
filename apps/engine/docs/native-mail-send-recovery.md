# Native mail send recovery and mailbox races

Follow-up to merged [PR #23](https://github.com/krokhale/mail-engine/pull/23), tested on 18 December 2026 from main `9102bc6`. This batch uses the actual Apple Mail, Thunderbird and Outlook interfaces on the retained synthetic multi-client account. [Client recovery limitations](native-send-limitations.md) remain separate from passing storage contracts. No runtime or dependency changes are included.

## Environment and evidence

Apple Mail 16.0 (3901.300.60.1.1), Thunderbird 162.0 (16226.12.3) and Outlook 16.115 (16.115.26110837), on macOS 27.3 (26C62). All share the same synthetic principal, not separately provisioned Kurrier users. IMAP uses verified implicit TLS on localhost:19995; SMTP uses verified implicit TLS on localhost:14657. SMTP only captures synthetic messages addressed to `receiver@mail-engine.test`; no Internet delivery is claimed. The separately running DAV service was untouched.

The owned mail service was upgraded to the already qualified main binary, SHA-256 `040f64780c96099a7d5398a62046d2544fa9fb50f8d9ca037869477c2498f022`, after a checksummed backup. Every existing message identity, folder/UID, blob and size was preserved. Account-file and principal credential fingerprints stayed unchanged throughout. Thunderbird refreshed existing, unsaved session passwords after its normal restart; no credential was rotated or newly saved. Personal accounts were not test targets.

The [sanitized evidence receipt](evidence/native-mail-recovery-2026-12-18.json) records versions, outcomes, UIDs, blob hashes and private receipt hashes. A separate canonical verifier passed **53 assertions** against stored messages/submissions, reply journals and blob checksums. It explicitly asserts the unresolved Outlook outcome rather than converting it into a passing recovery claim. Private snapshots, control scripts, backup and detailed assertion receipt remain under the local synthetic profile's `send-recovery/` directory; credentials are excluded from the committed receipt.

## Offline edits and sending

Each client saved an online draft, closed it, and reopened it with the expected original Unicode body. The owned IMAP/SMTP process was then unavailable for **287.801 seconds**. Each native composer changed its body from saved draft v1 to offline queued v2, including `café 日本語`, and invoked its send/queue action. Canonical storage remained unchanged during the outage and had no accepted Batch7 submission. Thunderbird explicitly used Work Offline and Send Later; its one-item local Outbox survived a normal app quit/reopen during the outage. Startup returned Thunderbird online, and its existing prompt preferences were left unchanged.

| Client | Observed recovery | Independent final outcome |
| --- | --- | --- |
| Outlook | Offline Send showed one Outbox item. It submitted automatically after service recovery and cleared Outbox. | One accepted receipt; Sent UID 6; accepted and Sent Message-ID/decoded body match v2; no active matching Draft. |
| Apple Mail | Try Later after a connection error retained the edited draft, but global Outbox showed zero messages. The v2 draft later reached server storage. Reopening that draft and sending after recovery succeeded. | One accepted receipt; Sent UID 7; matching Message-ID/decoded v2 body; no active matching Draft. Manual recovery, not automatic Outbox qualification. |
| Thunderbird | One queued item survived restart. Send Unsent Messages needed its existing SMTP session password. SMTP succeeded, but Sent saving failed before the separate IMAP session password was refreshed. Save preserved a local Sent copy. After IMAP sign-in, native Message → Copy To → the QA account's Sent recovered it without another send. | One accepted receipt; Sent UID 8; matching Message-ID/decoded v2 body. The old draft was subsequently marked Deleted and later absent; no manual draft purge was performed. |

The first Apple connection notice mentioned IMAP port 19995. Settings inspection confirmed incoming 19995 and outgoing 14657, with TLS enabled and automatic port management disabled. No port was changed. This does not establish the cause of the notice. Native text injection initially dropped non-ASCII in Apple/Thunderbird; the bodies were corrected using paste and independently verified before the outage. This automation issue is not attributed to the engine.

## Successful SMTP with failed Sent storage

For each client, a fresh synthetic draft was saved before a temporary SQLite BEFORE INSERT trigger rejected only messages entering this profile's Sent folder. SMTP remained available. The trigger had a five-minute automatic cleanup guard and was removed explicitly after each rejection. Canonical snapshots and server command logs confirmed one accepted SMTP attempt and rejected APPEND, with no corresponding Sent membership during the fault. No fault was injected into personal accounts or DAV.

| Client | Native response and recovery | Canonical result after recovery and restart |
| --- | --- | --- |
| Thunderbird | Displayed “sent but copy not placed” and offered Retry or local Save. Removing the fault and choosing **Retry** saved only Sent. | Exactly one accepted attempt and Sent UID 9 with matching accepted Message-ID/decoded body. The earlier HTML draft, with a different Message-ID, remains active at Drafts UID 26. Cleanup is not a complete pass. |
| Apple Mail | Displayed the APPEND failure. A local Sent row was initially visible but absent from server storage. After synchronization, the message appeared in **On My Mac → Recovered Messages (Engine Multi-Client QA)**. Native Move into the QA account's Sent recovered it. | Exactly one accepted attempt and Sent UID 10 with matching Message-ID/decoded body; no matching server Draft. Recovery required a manual mailbox move. |
| Outlook | SMTP accepted the message, while Send remained disabled/pressed. Escape returned to the mailbox. Sync and an explicit Work Offline/online cycle did not create a server Sent copy during this batch. The item remained in Drafts, whose Move/Copy actions were disabled. No second Send was chosen. | Exactly one accepted attempt, no Sent, and Drafts UID 30 retaining the edited decoded body. The draft has a different Message-ID from the accepted submission. This is an unresolved client recovery observation, with cause unclassified. |

All six submissions in the combined offline/fault batch retained distinct receipts and written reply-journal records. Written describes server-side transport knowledge, not proof of client receipt. No exactly-once claim follows. The retained Thunderbird/Outlook drafts must not be treated as proof that their messages were never accepted, and Message-ID equality cannot reconcile these particular draft/send identities. See the separate [limitation and operator guidance](native-send-limitations.md).

## Native mailbox races

Six fresh messages formed three target/neighbor pairs. Baseline Inbox target UIDs were 25, 27 and 29; neighbor UIDs were 26, 28 and 30. All bodies and Message-IDs were captured before native actions.

| Stale client path | Peer action | Observed reconciliation |
| --- | --- | --- |
| Apple Mail held its target in a separate message window. | Thunderbird's native Message → Move To moved it into Client QA. | The old Apple window initially displayed the original Inbox context, then closed as the peer move arrived. The attempted old control was invalidated; no delete was issued to another row. This qualifies window invalidation, not a completed stale Apple DELETE command. |
| Thunderbird explicitly worked offline and deleted its target to recoverable Trash locally. | Outlook's native Move → Choose Folder moved the still-present server target into Client QA before Thunderbird reconnected. | Reconnection retained exactly one peer destination copy and no extra Trash copy; the original Inbox target UID stayed absent. |
| Outlook explicitly worked offline and deleted its target locally. | Apple Mail's native Move moved the still-present server target into Client QA before Outlook reconnected. | Online/Sync retained exactly one peer destination copy and no extra Trash copy; the original Inbox target UID stayed absent. |

All three native clients subsequently displayed the same three Client QA messages. Canonical checks found target UIDs 1, 2 and 3 there, with exact original blobs/Message-IDs and no duplicate membership. Every neighbor retained its original Inbox identity, UID and bytes and was not deleted. Neighbor read state did change where native automatic next-row selection displayed it; this batch does **not** claim immutable Seen flags. UIDVALIDITY stayed unchanged. No SMTP capture was added by the race actions.

A final controlled mail-service restart preserved the complete message identity/UID/blob/size inventory and all credentials; authenticated verified-TLS IMAP/SMTP readiness passed. The restart does not model physical power loss. These native races cover bounded stale-window/queued-delete versus completed peer-move sequences, not simultaneous drag stress, multi-hour queues or every client conflict path. The broader concurrent protocol cases retain their separate [PR #23 attribution](mail-failure-recovery.md).

## Repeating the checks

Use a disposable or explicitly owned synthetic profile with verified TLS, a backup and uniquely labeled messages. Save and independently read drafts before injecting an outage. Inspect accepted receipts with a LEFT JOIN to reply journals; inspect every matching folder membership and decoded body before deciding to resend. To reproduce the Sent boundary, temporarily reject only that synthetic Sent folder's inserts, with guaranteed cleanup, then remove the rejection and exercise the client's save-only recovery. Preserve both the rejected-state and recovered-state snapshots. Never infer a server copy from a cached native row.

For races, record target and neighbor identities/UIDs/blobs first; keep the stale client offline while a native peer moves its target, verify the peer move canonically, then reconnect and inspect all memberships. Preserve automatic next-row selection observations separately from stale UID effects. Keep native outcomes and protocol-model results distinct.

Native lost-final-SMTP-reply behavior, broader race stress, deployment soak and operational recovery drills remain follow-up work. The evidence supports a bounded synthetic engineering pilot with explicit client recovery guidance; it does not sign off unattended primary mail or external delivery.
