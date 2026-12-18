# Operator recovery of an accepted submission

`recover-submission` repairs a missing Sent copy from an existing local capture receipt. It never sends SMTP, invents delivery success or automatically selects a leftover draft. The default is a preview. An explicit apply restores the accepted bytes and can move one precisely identified draft into recoverable Trash in the same metadata transaction.

This closes the operator recovery gap found in the [native Outlook/Thunderbird follow-up](client-sent-recovery-followup.md). Native automatic recovery remains described separately in [client limitations](native-send-limitations.md). SMTP is still synthetic capture-only; the command does not enable Internet delivery or Kurrier integration.

## Usage

Configure `MAIL_ENGINE_DATA` and the matching blob backend as for the owned profile. Supply the existing account password through private stdin, never command arguments or shell history.

```sh
mail-engine recover-submission qa@example.test RECEIPT
mail-engine recover-submission qa@example.test RECEIPT --apply
```

Preview and optionally retire an operator-reviewed leftover draft:

```sh
mail-engine recover-submission qa@example.test RECEIPT \
  --retire-draft Drafts UIDVALIDITY UID SHA256

mail-engine recover-submission qa@example.test RECEIPT \
  --retire-draft Drafts UIDVALIDITY UID SHA256 --apply
```

`--sent-folder NAME` selects a custom existing Sent destination. Preview contains the accepted subject/Message-ID, capture checksum, honest reply state, proposed or reused Sent membership, and the exact draft/Trash memberships if requested. It prints no message body or password. Opaque accepted data can be restored even when optional preview headers cannot be parsed. A proposed UID/storage ID is not reserved; apply recomputes allocation under the write transaction.

For this engineering pilot, locate candidate receipts and draft guards using a **read-only** metadata inspection, scoped to the intended synthetic login. These queries omit credentials:

```sql
SELECT s.id, s.created, s.sender, s.blob_hash, r.reply_state
FROM submissions s JOIN principals p ON p.id=s.principal
LEFT JOIN submission_replies r ON r.submission=s.id
WHERE p.login='qa@example.test' ORDER BY s.created DESC LIMIT 20;

SELECT f.name, f.validity, m.uid, m.blob_hash, m.flags
FROM messages m JOIN folders f ON f.id=m.folder
JOIN mailboxes b ON b.id=f.mailbox JOIN principals p ON p.id=b.owner
WHERE p.login='qa@example.test' AND f.name='Drafts' ORDER BY m.uid;
```

Close the relevant native compose editors first and inspect a fresh snapshot. Independently compare the accepted content with the chosen draft before supplying its guard. A checksum binds the command to the operator's selected version; it does **not** establish semantic equivalence to the accepted message. Draft and accepted Message-IDs can differ in real clients. Subject equality is also insufficient.

If no draft retirement is requested, every draft remains untouched. If a client offers save-only Retry or a recovered-message mailbox move, those remain useful native recovery paths. Check actual storage before choosing another Send action.

## Guarantees and limits

The authenticated active principal must own the captured receipt, its reply journal and all involved folders. The accepted blob and optional draft blob must exist and pass their checksums. Folder identity is rechecked after object reads, before committing. Legacy receipts without reply journals are refused instead of inventing a transport outcome. Accepted pending/uncertain outcomes remain labeled pending/uncertain; restoring Sent does not prove that the client received the success reply or that any remote provider accepted the mail.

An existing active **byte-exact** Sent copy is reused. Multiple exact copies or a matching copy marked Draft require inspection. A client may rewrite headers or MIME when making Sent; those different bytes are not automatically deduplicated by Message-ID or subject. Inspect existing Sent before applying a preview that proposes a new copy. In particular, the earlier Apple recovered-message move produced a different raw representation and is not a reason to run this repair again.

Draft retirement requires its current folder name, UIDVALIDITY, UID and exact stored SHA-256; the message must still be an active Draft. It is moved to the same principal's existing Trash with its original bytes, date and flags. Other versions, neighbors, deleted messages and folders are neither merged nor expunged. A stale UID, replaced folder or changed checksum rejects the entire operation.

Sent insertion/reuse, optional draft-to-Trash move and `submission_recoveries` journal commit together. Failures roll back membership and UID allocation. Repeating the **same receipt and intent** returns `already_recovered` without allocating another copy. The durable journal is separate from SMTP acceptance and does not deduplicate separate accepted attempts. If the operator changes the request, or the client subsequently moves/deletes a recorded recovered membership, repeat refuses further automatic repair; inspect the new state instead of resurrecting a user-deleted message. Choose the combined Sent/draft intent initially if both are needed.

The journal is an additive metadata table. New backups include it; verification/restoration accepts prior schemas and the new schema. Use a matching new binary to verify a new-format database snapshot; older binaries' strict backup-schema checks do not recognize the added table. Backup/restore and replay of the journal are tested. Account credentials and mailbox grants are unchanged.

## Pilot procedure

1. Keep the pilot synthetic and capture-only; record account, client build and incident time. Check accepted receipts before any resend.
2. Close the affected editor, take a backup, inspect the exact accepted content and fresh draft guard, then run preview. Stop if the evidence does not identify the intended versions.
3. Apply once. Confirm one intended Sent copy, the original draft bytes in recoverable Trash, no active target draft and unchanged SMTP acceptance count. Preserve the JSON result and repeat guard.
4. Synchronize clients and verify their actual views. Confirm no editor recreates a draft. Keep the incident and any native limitation separate from the passing operator repair.
5. Retain the backup and recovery journal. Do not purge Trash as part of recovery.

The current internal target is a local, bounded engineering pilot. [Independent uncertain-reply and mixed-workload tests](uncertain-smtp-pilot.md) exercise recovery across written/pending/uncertain outcomes. Native lost-final-reply qualification, any new deployment configuration, broader race stress and hosted transport remain separate gates; see [pilot readiness](internal-pilot-readiness.md).
