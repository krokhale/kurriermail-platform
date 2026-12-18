# Native conflicts, offline queues and contact fields

Follow-up after merged PR #19, based on main `c285985`, tracked by [#17](https://github.com/krokhale/mail-engine/issues/17). Native accounts and resources remain synthetic and local over trusted TLS. The [ten-case matrix](multi-client-compatibility.md) is the overview; [client limitations](client-limitations.md) are kept separately.

## Native conflicts

Two native editors opened the same original contact. Thunderbird held a changed phone and the original note while Apple Contacts saved a different note. Authenticated GET confirmed Apple’s changed bytes/ETag before Thunderbird saved. Thunderbird then uploaded its stale full contact without a visible conflict prompt: its phone edit persisted and Apple’s note reverted to the original. This is a reproduced lost update, not a passing conflict case. The installed Thunderbird module’s PUT path supplies no precondition headers; see the separate [Thunderbird Contacts limitation](thunderbird-contacts-limitation.md) and its primary upstream reference.

The same two native calendars were tested with an attendee-free event. Thunderbird held a changed title while Apple saved a title/description change. After GET confirmed Apple’s canonical write, Thunderbird Save and Close produced **Item changed on server**, offering discard/reload or overwrite. Discard/reload displayed Apple’s winning title; the canonical event retained Apple’s description and original time/UID. No forced overwrite was chosen.

For the reverse direction, Apple’s event editor displayed a local changed title while Thunderbird saved a new title first. Closing Apple’s editor and allowing synchronization eventually displayed Thunderbird’s winning title, with canonical GET retaining that winner. No conflict dialog was observed in Apple. This narrower result is not proof of an explicit Apple merge/choice workflow or every simultaneous-editor path.

## Longer offline queue and stale UID

The owned synthetic IMAP/SMTP process was stopped for **456.527 seconds**. All three clients locally queued four flags and four unread changes on separate four-message batches. Thunderbird used explicit File → Offline → Work Offline; its download prompt was answered Later with the existing prompt preference unchanged. The complete 24-change queue was held for **314.850 seconds** before restarting the server. Independent snapshots proved all twelve server messages stayed Seen and unflagged during the outage.

Apple and Outlook replayed after reconnection, including account-specific synchronization. They did not complete immediately when the first UI sync action returned; the earlier pending snapshot is retained. No replay-latency guarantee is inferred. Thunderbird was kept explicitly offline while Outlook moved Thunderbird’s fourth fixture into recoverable Trash. Independent storage confirmed original Inbox UID **19** was absent and the only membership was unflagged/Seen Trash UID **4** before Thunderbird reconnected.

| Client | Verified outcome |
| --- | --- |
| Apple Mail | All four original UIDs gained Flagged and became unread. |
| Outlook | All four original UIDs gained Flagged; three were unread in the independent result. The fourth was Seen after subsequent native preview/navigation, so its individual unread replay is not separately certified. |
| Thunderbird | The three still-valid Inbox UIDs gained Flagged and became unread; the client also added `$MDNSent`. The stale UID did not flag or mark the moved Trash copy unread and did not retarget a neighbor. |

Outlook’s native Move → Inbox then restored the moved message as fresh Inbox UID **24**. Thunderbird’s primary Inbox and Outlook each displayed a single unstarred/read restored copy. Independent checks found all twelve original blobs byte-exact, each with exactly one Inbox membership; Trash returned to zero through restoration without a purge. No SMTP capture was added. This controlled case covers a stale native queue replaying after a peer moves its target. Broader simultaneous drag, move and delete races remain unqualified. Multi-hour/day queues, queued sends and longer offline DAV edits remain follow-up.

## Contacts fields, photo and groups

A separate fresh contact carried two phone numbers, a preferred grouped phone with custom `QA Desk` label, a yearless birthday, leap-day anniversary, PNG photo, Unicode note and unknown extension. Thunderbird edited the note and saved as vCard3. Apple received that edit, displayed the custom label and yearless birthday, then changed the second phone and note. Independent GET retained the same UID, both intended phone values, label association, anniversary date, photo and unknown extension through both writes.

Thunderbird rendered the preferred phone as Work rather than the custom label. Neither client displayed the seeded anniversary in the inspected card/editor even though it survived in stored data. Display/edit semantics for arbitrary date/label extensions are not claimed; preservation and native display are distinct results.

Apple’s native photo editor zoomed/cropped the checkerboard and saved a changed image. Independent decoded PHOTO changed from the original PNG to a **2,483-byte 128×128 JPEG**. Thunderbird synchronized and visibly rendered the changed checkerboard along with Apple’s new phone and note. Pixel identity after client resizing is not promised.

Apple created a new list from the selected synthetic contact, renamed it, and stored a CardDAV group containing only that contact UID. Native Remove From List persisted an empty member set while leaving the original contact present. This did not delete the card or any personal group. Thunderbird’s CardDAV New List action is disabled and its installed provider declares no mailing-list support; generic server group representation/conversion is independent of that native editing limitation.

## Validation and boundaries

DAV 29 adds a native-style vCard3/vCard4 negotiated-edit regression: both representations expose the canonical ETag; a first conditional edit wins; stale conditional PUT and DELETE return 412 without changing it; a deliberate refetch/merge retains both changes, custom label, anniversary, photo and unknown extension. The first run exposed overly case-sensitive test assertions, not resource loss. Those failed receipts remain private; corrected checks allow valid property-name normalization and line folding.

Both full verified-TLS DAV suites passed **all 29 cases**, on filesystem and local S3. Python syntax, local documentation links and current test/source hashes were checked. The unchanged protocol suite retains its prior PR #19 results: 38 filesystem passes plus four S3-only skips, and all 42 S3 cases. No new protocol or Rust run is claimed.

The temporary bounded display-awake hold was stopped. Contacts’ test-account fetch interval was restored from Every minute to its original Automatically, with the account enabled. Thunderbird was left online, and the owned mail server remained running. Private receipts retain canonical intermediate versions, native observations, source hashes and the initial failed assertions. No credentials or personal contact/message data are committed.

No runtime Rust or dependency changes are introduced in this batch. Native binary attribution remains in the prior [qualification record](client-compatibility-followup.md). New tests use the same verified runtime with disposable filesystem/S3 profiles. Production delivery, Kurrier, SES, scheduling and universal client certification remain outside this work.
