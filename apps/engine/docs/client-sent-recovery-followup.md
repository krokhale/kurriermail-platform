# Outlook Sent recovery and Thunderbird draft cleanup follow-up

Follow-up to merged [PR #24](https://github.com/krokhale/mail-engine/pull/24), based on main `d8c31a0`, on 18 December 2026. This batch adds an authenticated, preview-first [operator recovery command](submission-recovery.md), exercises the retained native failures, and preserves [client limitations](native-send-limitations.md) separately. It does not change generic SMTP retries or add automatic server-managed Sent.

## Native investigation

Outlook's already downloaded update was applied using its Restart Now action: 16.115 (16.115.26110837) → **16.118 (16.118.26121439)**. The original accepted message still had no Sent copy after restart/Sync and retained a draft. A fresh 16.118 control was saved, closed and reopened before Send. A temporary rejection of only the synthetic Sent folder's inserts left one accepted SMTP receipt, no Sent and a retained draft. The failure therefore reproduced in a fresh updated-client path; updating alone did not close it. Feedback was canceled without submitting anything.

Outlook autosave replaced the old retained draft's UID 30 with later UIDs, eventually UID **38**; the fresh case settled at Drafts UID **39**. Both native editors were closed before operator repair, and the Window menu confirmed only the main mailbox. A deliberate attempt to repair using stale UID 30 was refused without changing message inventory or receipts. This illustrates why cleanup must use a fresh UIDVALIDITY/UID/hash guard rather than a historical UID or Message-ID.

Thunderbird remains **162.0 (16226.12.3)**. A freshly saved normal-send control existed canonically at Drafts UID 31, while the client reported three messages but displayed only the two older rows. Native Repair Folder on only the synthetic Drafts folder rebuilt its index and displayed the control; no server bytes were changed by repair. Reopening and sending that acknowledged draft left exactly one accepted attempt, Sent UID **11**, and no active control draft.

A second uniquely labeled draft was seeded through authenticated IMAP, then opened in Thunderbird's native composer as Drafts UID **32**. Sent storage was temporarily rejected while SMTP remained available. Thunderbird displayed its sent-but-copy-not-saved prompt. The source draft was already absent by the rejected-state snapshot. After removing the fault and choosing native **Retry**, Sent UID **12** contained the accepted Message-ID/decoded body, with one accepted attempt and no active control draft. This narrows the earlier leftover-draft observation: it does not reproduce in every reopened-draft Retry path. The original Drafts UID 26 still required explicit cleanup; neither that history nor the index discrepancy is relabeled as an engine fix.

The two new Thunderbird controls and fresh Outlook control were synthetic local captures only. The owned mail/DAV credentials were not changed or newly saved. Unrelated Thunderbird DAV prompts for the synthetic Carol account were canceled; DAV testing was not resumed.

## Retained-case operator recovery

The new command was previewed and applied against the exact retained profile after a backup. Before retiring any draft, canonical decoded content was independently compared with its corresponding accepted capture. Different draft/send Message-IDs were retained honestly. Each operation was immediately repeated and returned `already_recovered`.

| Case | Operator action | Canonical result |
| --- | --- | --- |
| Original Outlook failure from 16.115 | Restore accepted receipt bytes; move current guarded Drafts UID 38 to recoverable Trash | Sent UID **13**, Trash UID **5**, one original accepted attempt, no active target Draft |
| Fresh Outlook 16.118 failure | Restore accepted receipt bytes; move guarded Drafts UID 39 to recoverable Trash | Sent UID **14**, Trash UID **6**, one accepted attempt, no active target Draft |
| Original Thunderbird leftover draft | Reuse its existing byte-exact Sent UID 9; move guarded Drafts UID 26 to recoverable Trash | Sent UID **9** unchanged, Trash UID **7**, one original accepted attempt, no active target Draft |

All accepted receipt/blob/reply-state rows were unchanged, and every untargeted message identity/folder/UID/blob/size remained unchanged. All three retired drafts kept their exact original blobs in recoverable Trash. Shared active Drafts became empty. Outlook, Thunderbird and Apple Mail subsequently displayed the repaired Sent messages; Thunderbird and Apple explicitly displayed zero drafts. Outlook was normally quit/reopened after repair and retained the repaired state without recreating the drafts.

The repair uses local capture receipts and changes storage only. The native Outlook automatic Sent recovery problem and the narrower Thunderbird saved-composer/index observations remain separately documented. An operator-assisted passing recovery is not a passing automatic client retry or an exactly-once delivery promise.

## Implementation and validation

The command authenticates the account, verifies accepted receipt/journal ownership and blob checksums, checks explicit draft identity, then commits Sent, optional recoverable draft move and its repeat journal in one immediate transaction. It does no SMTP work. Exact existing Sent bytes can be reused; Message-ID is not an automatic reconciliation key. Applying with a stale guard or reapplying after a user changes recovered memberships refuses further mutation.

Ten recovery unit cases cover preview/apply/repeat, exact Sent reuse, stale guards and folder identity, principal isolation/revocation, missing journal/blob, failures at Sent/Trash/journal insertion, concurrent operators, restart and filesystem backup/restore, opaque accepted data, and honest uncertain reply handling. The complete Rust suite passes **33 tests**. Formatting, locked build and clippy with warnings denied pass.

The complete independent protocol suite adds case **50** for authenticated CLI preview, foreign-principal refusal, journal-insert fault rollback, exact-byte reads through verified TLS, unrelated deleted-draft preservation, kill/restart and idempotent reapply. Filesystem passes **46 cases with five S3-only skips**; local S3 passes **all 51**. The full DAV regression suite passes **33 cases**. Final source/binary/log hashes and native canonical receipts are retained privately, with a sanitized committed evidence receipt. Native client outcomes are distinct from these protocol models. The [sanitized evidence receipt](evidence/client-sent-recovery-2026-12-18.json) records final source/binary/log fingerprints and the initial operator-repair binary separately. Native controls initially used the previously qualified protocol service; final-binary no-op replays and the subsequent service upgrade preserved the repaired state.

A retained-profile backup/verify/filesystem-restore drill verified **1,054 objects**. The restored clone retained all message, receipt and recovery-journal identities, and final-binary repair replays made no changes on the source, restored clone or restarted service. All credentials were unchanged. A final verifier passed **1,088 assertions**, including per-message checks for every untargeted original membership and exact source/binary attribution; these are data assertions, not 1,088 distinct test scenarios. Temporary Sent faults and the owned display hold were removed.

Native lost-final-SMTP-reply behavior, broader mailbox stress and deployment-specific soak/recovery remain follow-up. This work provides a concrete incident repair path for the bounded internal pilot; it does not approve unattended primary mail, hosted listeners, Kurrier provisioning or SES delivery.

## Primary reference context

Mozilla's [compose listener source](https://searchfox.org/comm-central/source/mailnews/compose/src/nsMsgCompose.cpp) separates send/copy callbacks and draft removal. Its current development source is context, not proof of the installed binary's exact cause. [Bug 406929](https://bugzilla.mozilla.org/show_bug.cgi?id=406929) and [bug 2053691](https://bugzilla.mozilla.org/show_bug.cgi?id=2053691) discuss related Sent-copy failures; this batch does not establish that either report is the same defect. Microsoft's [IMAP Sent-copy guidance](https://support.microsoft.com/en-us/outlook/imap-sent-messages-outlook-for-mac-duplicated-and-unread-in-sent-items-folder) documents that client and server Sent creation can both produce copies. It supports keeping explicit repair separate from an automatic server-copy policy, not a diagnosis of the observed failure.
