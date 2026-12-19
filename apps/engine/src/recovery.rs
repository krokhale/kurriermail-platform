//! Explicit local repair of an accepted capture. Never submits SMTP or guesses a draft.
use crate::store::{Folder, Principal, Store, check_folder};
use anyhow::{Context, Result, ensure};
use chrono::Utc;
use mailparse::MailHeaderMap;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DraftGuard {
    pub folder: String,
    pub uid_validity: u32,
    pub uid: u32,
    pub sha256: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RecoveryRequest {
    pub receipt: String,
    pub sent_folder: String,
    pub retire_draft: Option<DraftGuard>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Membership {
    pub storage_id: String,
    pub folder: String,
    pub folder_id: i64,
    pub uid_validity: u32,
    pub uid: u32,
    pub sha256: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetiredDraft {
    pub source: Membership,
    pub trash: Membership,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryReport {
    pub status: String,
    pub request: RecoveryRequest,
    pub captured_sha256: String,
    pub reply_state: String,
    pub subject: String,
    pub message_id: String,
    pub sent_reused: bool,
    pub sent: Membership,
    pub retired_draft: Option<RetiredDraft>,
}

pub(crate) fn init(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS submission_recoveries(receipt TEXT PRIMARY KEY REFERENCES submissions(id), principal TEXT NOT NULL REFERENCES principals(id), report TEXT NOT NULL, created TEXT NOT NULL);")?;
    Ok(())
}
fn membership(f: &Folder, id: String, uid: u32, hash: String) -> Membership {
    Membership {
        storage_id: id,
        folder: f.name.clone(),
        folder_id: f.id,
        uid_validity: f.validity,
        uid,
        sha256: hash,
    }
}
fn insert(
    db: &Connection,
    m: &Membership,
    size: usize,
    date: &str,
    flags: &BTreeSet<String>,
) -> Result<()> {
    ensure!(m.uid < u32::MAX, "UID space exhausted");
    db.execute("INSERT INTO messages(id,folder,uid,blob_hash,size,internal_date,flags) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![m.storage_id,m.folder_id,m.uid,m.sha256,size as i64,date,serde_json::to_string(flags)?])?;
    ensure!(
        db.execute(
            "UPDATE folders SET next_uid=next_uid+1 WHERE id=?1 AND next_uid=?2",
            params![m.folder_id, m.uid]
        )? == 1,
        "mailbox UID allocation changed"
    );
    Ok(())
}
fn still_present(db: &Connection, p: &Principal, m: &Membership, sent: bool) -> Result<()> {
    let flags: String = db.query_row("SELECT m.flags FROM messages m JOIN folders f ON f.id=m.folder WHERE m.id=?1 AND m.folder=?2 AND m.uid=?3 AND m.blob_hash=?4 AND f.mailbox=?5 AND f.validity=?6", params![m.storage_id,m.folder_id,m.uid,m.sha256,p.mailbox,m.uid_validity], |r|r.get(0)).context("recovered membership changed; inspect before further repair")?;
    let flags: BTreeSet<String> = serde_json::from_str(&flags)?;
    ensure!(
        !flags
            .iter()
            .any(|f| f.eq_ignore_ascii_case("\\Deleted")
                || (sent && f.eq_ignore_ascii_case("\\Draft"))),
        "recovered membership flags changed; inspect before further repair"
    );
    Ok(())
}
impl Store {
    /// Preview by default. Apply is one metadata transaction and a durable repeat guard.
    /// The operator chooses the draft: its hash guards identity, not semantic equivalence.
    pub fn recover_submission(
        &self,
        p: &Principal,
        request: &RecoveryRequest,
        apply: bool,
    ) -> Result<RecoveryReport> {
        let sent = self.folder(p, &request.sent_folder)?;
        let draft_folder = request
            .retire_draft
            .as_ref()
            .map(|g| -> Result<Folder> {
                ensure!(
                    g.uid > 0 && g.uid_validity > 0,
                    "draft UID and UIDVALIDITY must be positive"
                );
                crate::blob::validate(&g.sha256, None)?;
                let f = self.folder(p, &g.folder)?;
                ensure!(
                    f.id != sent.id && f.validity == g.uid_validity,
                    "draft mailbox identity changed"
                );
                Ok(f)
            })
            .transpose()?;
        let trash = draft_folder
            .as_ref()
            .map(|f| -> Result<Folder> {
                let t = self.folder(p, "Trash")?;
                ensure!(
                    t.id != f.id && t.id != sent.id,
                    "draft, Sent and Trash must be distinct"
                );
                Ok(t)
            })
            .transpose()?;
        let (hash, created, reply): (String, String, String) = {
            let db = self
                .db
                .lock()
                .map_err(|_| anyhow::anyhow!("store unavailable"))?;
            db.query_row("SELECT s.blob_hash,s.created,r.reply_state FROM submissions s LEFT JOIN submission_replies r ON r.submission=s.id WHERE s.id=?1 AND s.principal=?2 AND s.state='captured'",params![request.receipt,p.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).context("accepted receipt or reply journal unavailable for this principal")?
        };
        // Object reads happen outside the metadata lock; all identities are rechecked below.
        let bytes = self.read_blob(&hash)?;
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)) == hash,
            "accepted blob checksum mismatch"
        );
        let draft_bytes = request
            .retire_draft
            .as_ref()
            .map(|g| -> Result<Vec<u8>> {
                let b = self.read_blob(&g.sha256)?;
                ensure!(
                    format!("{:x}", Sha256::digest(&b)) == g.sha256,
                    "draft blob checksum mismatch"
                );
                Ok(b)
            })
            .transpose()?;
        let headers = crate::mime::parse_headers_only(&bytes).ok();
        let mut db = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("store unavailable"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_folder(&tx, p, &sent)?;
        if let Some(f) = &draft_folder {
            check_folder(&tx, p, f)?;
        }
        if let Some(f) = &trash {
            check_folder(&tx, p, f)?;
        }
        ensure!(tx.query_row("SELECT EXISTS(SELECT 1 FROM submissions s JOIN submission_replies r ON r.submission=s.id WHERE s.id=?1 AND s.principal=?2 AND s.blob_hash=?3 AND s.state='captured')",params![request.receipt,p.id,hash],|r|r.get::<_,bool>(0))?,"accepted receipt changed");
        let previous: Option<String> = tx
            .query_row(
                "SELECT report FROM submission_recoveries WHERE receipt=?1 AND principal=?2",
                params![request.receipt, p.id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(previous) = previous {
            let mut report: RecoveryReport = serde_json::from_str(&previous)?;
            ensure!(
                report.request == *request
                    && report.captured_sha256 == hash
                    && report.sent.folder_id == sent.id
                    && report.sent.uid_validity == sent.validity,
                "recovery intent or mailbox identity changed; inspect before further repair"
            );
            still_present(&tx, p, &report.sent, true)?;
            if let Some(d) = &report.retired_draft {
                still_present(&tx, p, &d.trash, false)?;
            }
            report.status = "already_recovered".into();
            return Ok(report);
        }
        let candidate = {
            let mut q = tx.prepare(
                "SELECT id,uid,flags FROM messages WHERE folder=?1 AND blob_hash=?2 ORDER BY uid",
            )?;
            q.query_map(params![sent.id, hash], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, u32>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut matching = Vec::new();
        for (id, uid, flags) in candidate {
            let flags: BTreeSet<String> = serde_json::from_str(&flags)?;
            if !flags.iter().any(|f| f.eq_ignore_ascii_case("\\Deleted")) {
                ensure!(
                    !flags.iter().any(|f| f.eq_ignore_ascii_case("\\Draft")),
                    "matching Sent copy is marked Draft; inspect before repair"
                );
                matching.push(membership(&sent, id, uid, hash.clone()));
            }
        }
        ensure!(
            matching.len() <= 1,
            "multiple exact Sent copies; inspect before repair"
        );
        let sent_reused = !matching.is_empty();
        let sent_member = matching.pop().unwrap_or_else(|| {
            membership(&sent, Uuid::new_v4().to_string(), sent.next, hash.clone())
        });
        // Refresh next_uid under the same write transaction, not the pre-object-read Folder.
        let mut sent_member = sent_member;
        if !sent_reused {
            sent_member.uid =
                tx.query_row("SELECT next_uid FROM folders WHERE id=?1", [sent.id], |r| {
                    r.get(0)
                })?;
            ensure!(sent_member.uid < u32::MAX, "UID space exhausted");
        }
        let mut draft_metadata = None;
        let retired_draft = if let (Some(g), Some(f), Some(t)) =
            (&request.retire_draft, &draft_folder, &trash)
        {
            let (id,stored_hash,size,date,flags): (String,String,i64,String,String) = tx.query_row("SELECT id,blob_hash,size,internal_date,flags FROM messages WHERE folder=?1 AND uid=?2",params![f.id,g.uid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).context("draft UID absent; inspect before repair")?;
            let flags: BTreeSet<String> = serde_json::from_str(&flags)?;
            ensure!(
                stored_hash == g.sha256
                    && Some(size as usize) == draft_bytes.as_ref().map(Vec::len),
                "draft bytes changed; inspect before repair"
            );
            ensure!(
                flags.iter().any(|f| f.eq_ignore_ascii_case("\\Draft"))
                    && !flags.iter().any(|f| f.eq_ignore_ascii_case("\\Deleted")),
                "target must be an active Draft"
            );
            let uid: u32 =
                tx.query_row("SELECT next_uid FROM folders WHERE id=?1", [t.id], |r| {
                    r.get(0)
                })?;
            ensure!(uid < u32::MAX, "UID space exhausted");
            draft_metadata = Some((size as usize, date, flags));
            Some(RetiredDraft {
                source: membership(f, id, g.uid, stored_hash.clone()),
                trash: membership(t, Uuid::new_v4().to_string(), uid, stored_hash),
            })
        } else {
            None
        };
        let report = RecoveryReport {
            status: if apply { "applied" } else { "preview" }.into(),
            request: request.clone(),
            captured_sha256: hash,
            reply_state: reply,
            subject: headers
                .as_ref()
                .and_then(|m| m.headers.get_first_value("Subject"))
                .unwrap_or_default(),
            message_id: headers
                .as_ref()
                .and_then(|m| m.headers.get_first_value("Message-ID"))
                .unwrap_or_default(),
            sent_reused,
            sent: sent_member,
            retired_draft,
        };
        if !apply {
            return Ok(report);
        }
        if !report.sent_reused {
            insert(
                &tx,
                &report.sent,
                bytes.len(),
                &created,
                &BTreeSet::from(["\\Seen".into()]),
            )?;
        }
        if let (Some(d), Some((size, date, flags))) = (&report.retired_draft, draft_metadata) {
            insert(&tx, &d.trash, size, &date, &flags)?;
            ensure!(
                tx.execute(
                    "DELETE FROM messages WHERE id=?1 AND folder=?2 AND uid=?3 AND blob_hash=?4",
                    params![
                        d.source.storage_id,
                        d.source.folder_id,
                        d.source.uid,
                        d.source.sha256
                    ]
                )? == 1,
                "draft identity changed"
            );
        }
        tx.execute(
            "INSERT INTO submission_recoveries VALUES(?1,?2,?3,?4)",
            params![
                request.receipt,
                p.id,
                serde_json::to_string(&report)?,
                Utc::now().to_rfc3339()
            ],
        )?;
        tx.commit()?;
        // CLI runs in a separate process: existing IMAP sessions also reconcile on refresh/IDLE.
        let _ = self.events.send(sent.id);
        if let Some(f) = draft_folder {
            let _ = self.events.send(f.id);
        }
        if let Some(f) = trash {
            let _ = self.events.send(f.id);
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PASSWORD: &str = "synthetic-recovery-password";
    const ACCEPTED: &[u8] = b"From: recovery@engine.test\r\nTo: receiver@engine.test\r\nSubject: accepted proof\r\nMessage-ID: <accepted@engine.test>\r\n\r\nAccepted body.\r\n";
    const DRAFT: &[u8] = b"From: recovery@engine.test\r\nSubject: saved draft\r\nMessage-ID: <different-draft@engine.test>\r\n\r\nOlder draft version.\r\n";
    fn fixture() -> Result<(tempfile::TempDir, Store, Principal, RecoveryRequest)> {
        let dir = tempfile::tempdir()?;
        let s = Store::open(dir.path())?;
        let p = s.create_account("recovery@engine.test", PASSWORD)?;
        let receipt = s.capture(
            &p,
            &p.login,
            &["receiver@engine.test".into()],
            ACCEPTED,
            "recovery-session",
        )?;
        s.record_submission_reply(&receipt, true)?;
        let (validity, uid) = s.append(
            &p,
            "Drafts",
            DRAFT,
            BTreeSet::from(["\\Draft".into()]),
            None,
        )?;
        let request = RecoveryRequest {
            receipt,
            sent_folder: "Sent".into(),
            retire_draft: Some(DraftGuard {
                folder: "Drafts".into(),
                uid_validity: validity,
                uid,
                sha256: format!("{:x}", Sha256::digest(DRAFT)),
            }),
        };
        Ok((dir, s, p, request))
    }
    fn count(s: &Store, table: &str) -> i64 {
        s.db.lock()
            .unwrap()
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }
    #[test]
    fn preview_apply_repeat_and_restart_preserve_exact_bytes_and_neighbor() -> Result<()> {
        let (dir, s, p, r) = fixture()?;
        let (_, neighbor) = s.append(
            &p,
            "Drafts",
            b"Subject: peer\r\n\r\nUnrelated",
            BTreeSet::from(["\\Draft".into(), "\\Deleted".into()]),
            None,
        )?;
        let before = count(&s, "messages");
        let next = s.folder(&p, "Sent")?.next;
        let preview = s.recover_submission(&p, &r, false)?;
        assert_eq!(preview.status, "preview");
        assert!(!preview.sent_reused);
        assert_eq!(count(&s, "messages"), before);
        assert_eq!(count(&s, "submission_recoveries"), 0);
        assert_eq!(s.folder(&p, "Sent")?.next, next);
        let applied = s.recover_submission(&p, &r, true)?;
        assert_eq!(applied.status, "applied");
        assert_eq!(s.captured_count()?, 1);
        assert_eq!(s.read_blob(&applied.sent.sha256)?, ACCEPTED);
        let retired = applied.retired_draft.as_ref().unwrap();
        assert_eq!(s.read_blob(&retired.trash.sha256)?, DRAFT);
        let drafts = s.messages(&p, &s.folder(&p, "Drafts")?)?;
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].uid, neighbor);
        assert!(drafts[0].flags.contains("\\Deleted"));
        let repeated = s.recover_submission(&p, &r, true)?;
        assert_eq!(repeated.status, "already_recovered");
        assert_eq!(repeated.sent.uid, applied.sent.uid);
        assert_eq!(count(&s, "messages"), before + 1);
        assert_eq!(count(&s, "submission_recoveries"), 1);
        drop(s);
        let s = Store::open(dir.path())?;
        let p = s.authenticate(&p.login, PASSWORD.as_bytes())?.unwrap();
        assert_eq!(
            s.recover_submission(&p, &r, false)?.status,
            "already_recovered"
        );
        assert_eq!(s.captured_count()?, 1);
        let backup = dir.path().join("backup");
        crate::backup::create(&s, &backup)?;
        let restored = dir.path().join("restored");
        crate::backup::restore_filesystem(&backup, &restored)?;
        let restored = Store::open(&restored)?;
        let p = restored
            .authenticate(&p.login, PASSWORD.as_bytes())?
            .unwrap();
        assert_eq!(
            restored.recover_submission(&p, &r, true)?.status,
            "already_recovered"
        );
        Ok(())
    }
    #[test]
    fn reuse_exact_sent_without_resend_or_new_uid() -> Result<()> {
        let (_dir, s, p, r) = fixture()?;
        let (_, uid) = s.append(
            &p,
            "Sent",
            ACCEPTED,
            BTreeSet::from(["\\Seen".into()]),
            None,
        )?;
        let next = s.folder(&p, "Sent")?.next;
        let report = s.recover_submission(&p, &r, true)?;
        assert!(report.sent_reused);
        assert_eq!(report.sent.uid, uid);
        assert_eq!(s.folder(&p, "Sent")?.next, next);
        assert_eq!(s.captured_count()?, 1);
        assert_eq!(s.messages(&p, &s.folder(&p, "Drafts")?)?.len(), 0);
        Ok(())
    }
    #[test]
    fn stale_preview_hash_and_folder_identity_refuse_all_mutation() -> Result<()> {
        let (_dir, s, p, mut r) = fixture()?;
        s.recover_submission(&p, &r, false)?;
        let expected = r.retire_draft.as_ref().unwrap().sha256.clone();
        r.retire_draft.as_mut().unwrap().sha256 = "0".repeat(64);
        assert!(s.recover_submission(&p, &r, true).is_err());
        assert_eq!(s.messages(&p, &s.folder(&p, "Sent")?)?.len(), 0);
        r.retire_draft.as_mut().unwrap().sha256 = expected;
        let draft = s.folder(&p, "Drafts")?;
        s.copy_move(
            &p,
            &draft,
            &[r.retire_draft.as_ref().unwrap().uid],
            "Trash",
            true,
        )?;
        s.append(
            &p,
            "Drafts",
            DRAFT,
            BTreeSet::from(["\\Draft".into()]),
            None,
        )?;
        assert!(s.recover_submission(&p, &r, true).is_err());
        assert_eq!(count(&s, "submission_recoveries"), 0);
        s.delete_folder(&p, "Drafts")?;
        s.create_folder(&p, "Drafts")?;
        assert!(s.recover_submission(&p, &r, true).is_err());
        assert_eq!(s.folder(&p, "Sent")?.next, 1);
        Ok(())
    }
    #[test]
    fn rejects_cross_principal_missing_journal_and_revocation() -> Result<()> {
        let (_dir, s, p, r) = fixture()?;
        let b = s.create_account("other@engine.test", PASSWORD)?;
        assert!(s.recover_submission(&b, &r, true).is_err());
        s.db.lock().unwrap().execute(
            "DELETE FROM submission_replies WHERE submission=?1",
            [&r.receipt],
        )?;
        assert!(s.recover_submission(&p, &r, true).is_err());
        assert_eq!(count(&s, "submission_recoveries"), 0);
        s.disable_principal(&p.login)?;
        assert!(s.recover_submission(&p, &r, false).is_err());
        Ok(())
    }
    #[test]
    fn failure_at_each_insert_rolls_back_sent_draft_trash_uids_and_journal() -> Result<()> {
        for stage in ["sent", "trash", "journal"] {
            let (_dir, s, p, r) = fixture()?;
            let table = if stage == "journal" {
                "submission_recoveries"
            } else {
                "messages"
            };
            let condition = match stage {
                "sent" => format!(" WHEN NEW.folder={}", s.folder(&p, "Sent")?.id),
                "trash" => format!(" WHEN NEW.folder={}", s.folder(&p, "Trash")?.id),
                _ => String::new(),
            };
            s.db.lock().unwrap().execute_batch(&format!("CREATE TRIGGER recovery_fault BEFORE INSERT ON {table}{condition} BEGIN SELECT RAISE(ABORT,'synthetic recovery fault'); END;"))?;
            assert!(s.recover_submission(&p, &r, true).is_err(), "{stage}");
            assert_eq!(count(&s, "messages"), 1);
            assert_eq!(count(&s, "submission_recoveries"), 0);
            assert_eq!(s.folder(&p, "Sent")?.next, 1);
            assert_eq!(s.folder(&p, "Trash")?.next, 1);
            assert_eq!(s.captured_count()?, 1);
            s.db.lock()
                .unwrap()
                .execute_batch("DROP TRIGGER recovery_fault")?;
            assert_eq!(s.recover_submission(&p, &r, true)?.status, "applied");
        }
        Ok(())
    }
    #[test]
    fn concurrent_operators_commit_only_one_repair() -> Result<()> {
        let (dir, s, p, r) = fixture()?;
        let other = Store::open(dir.path())?;
        let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
        let reports = std::thread::scope(|scope| {
            let a = scope.spawn(|| {
                gate.wait();
                s.recover_submission(&p, &r, true)
            });
            let b = scope.spawn(|| {
                gate.wait();
                other.recover_submission(&p, &r, true)
            });
            (a.join().unwrap(), b.join().unwrap())
        });
        let a = reports.0?;
        let b = reports.1?;
        assert_eq!(a.sent.uid, b.sent.uid);
        assert_eq!(count(&s, "submission_recoveries"), 1);
        assert_eq!(count(&s, "messages"), 2);
        assert_eq!(s.captured_count()?, 1);
        Ok(())
    }
    #[test]
    fn repeat_refuses_to_resurrect_a_changed_recovered_membership() -> Result<()> {
        let (_dir, s, p, r) = fixture()?;
        let report = s.recover_submission(&p, &r, true)?;
        let sent = s.folder(&p, "Sent")?;
        s.copy_move(&p, &sent, &[report.sent.uid], "INBOX", true)?;
        assert!(s.recover_submission(&p, &r, true).is_err());
        assert_eq!(s.messages(&p, &s.folder(&p, "Sent")?)?.len(), 0);
        assert_eq!(count(&s, "submission_recoveries"), 1);
        Ok(())
    }
    #[test]
    fn accepted_uncertain_reply_stays_uncertain_and_peer_draft_survives() -> Result<()> {
        let (_dir, s, p, mut r) = fixture()?;
        s.db.lock().unwrap().execute(
            "UPDATE submission_replies SET reply_state='uncertain' WHERE submission=?1",
            [&r.receipt],
        )?;
        r.retire_draft = None;
        s.append(
            &p,
            "Drafts",
            DRAFT,
            BTreeSet::from(["\\Draft".into()]),
            None,
        )?;
        let report = s.recover_submission(&p, &r, true)?;
        assert_eq!(report.reply_state, "uncertain");
        assert_eq!(s.messages(&p, &s.folder(&p, "Drafts")?)?.len(), 2);
        assert_eq!(s.captured_count()?, 1);
        Ok(())
    }
    #[test]
    fn opaque_accepted_bytes_do_not_require_parseable_preview_headers() -> Result<()> {
        let (_dir, s, p, mut request) = fixture()?;
        let raw = b"Opaque accepted data without a header separator.\r\n";
        request.receipt = s.capture(
            &p,
            &p.login,
            &["receiver@engine.test".into()],
            raw,
            "opaque-session",
        )?;
        request.retire_draft = None;
        let report = s.recover_submission(&p, &request, true)?;
        assert_eq!(s.read_blob(&report.sent.sha256)?, raw);
        assert_eq!(report.subject, "");
        assert_eq!(report.reply_state, "pending");
        Ok(())
    }

    #[test]
    fn missing_accepted_blob_and_non_draft_target_are_not_repaired() -> Result<()> {
        let (dir, s, p, r) = fixture()?;
        let hash = s.recover_submission(&p, &r, false)?.captured_sha256;
        std::fs::remove_file(dir.path().join("blobs").join(&hash))?;
        assert!(s.recover_submission(&p, &r, true).is_err());
        assert_eq!(count(&s, "submission_recoveries"), 0);
        let (_dir, s, p, r) = fixture()?;
        let f = s.folder(&p, "Drafts")?;
        s.set_flags(
            &p,
            &f,
            r.retire_draft.as_ref().unwrap().uid,
            &BTreeSet::new(),
        )?;
        assert!(s.recover_submission(&p, &r, true).is_err());
        assert_eq!(s.folder(&p, "Sent")?.next, 1);
        Ok(())
    }
}
