# Multi-client compatibility follow-up

Post-merge work after PR #18, based on main `1514ded`, tracked by [#17](https://github.com/krokhale/mail-engine/issues/17). The [ten-case matrix](multi-client-compatibility.md) remains the overview. The subsequent [native conflict/offline/Contacts batch](native-conflicts-offline-contacts.md) records results after this PR; [client limitations](client-limitations.md) remain separate. The [Thunderbird unexpected-outage limitation](thunderbird-offline-limitation.md) is now a separate record; its failed cases and successful explicit-offline workaround are preserved without holding up unrelated qualification. A separate [Thunderbird leap-day recurrence limitation](thunderbird-recurrence-limitation.md) records a newly reproduced client difference and tested workaround.

## Native mail results

Apple Mail on macOS 27.3, Thunderbird 162.0 and Outlook for Mac 16.115 used the same existing synthetic account over trusted implicit TLS. Personal accounts, default applications and system trust were preserved. SMTP remains local synthetic capture only.

| Case | Native result and independent verification |
| --- | --- |
| Recoverable delete in every client | Outlook, Thunderbird and Apple Mail each deleted a separate synthetic multipart message to the same server Trash. No permanent Trash purge was performed. |
| Restore across clients | Outlook restored its own fixture; Apple Mail restored Thunderbird’s fixture; Thunderbird restored Apple’s fixture using its native Message → Move To → account Inbox action. Peers observed removals/arrivals, and Outlook listed all three restored messages. |
| Restore identity and bytes | Each original UID 6/7/8 was absent afterward; restored memberships received UIDs 11/10/9 respectively. Independent storage checks found exactly one active Inbox membership per original blob and unchanged bytes. Apple Mail observed Trash return to zero through restoration. |
| Larger mailbox | All three displayed 1,004 messages in the same international child folder: an earlier retained message, 1,000 new small markers and three MIME/attachment fixtures. Outlook rendered marker 0806; Thunderbird opened marker 0020 and searched/opened 0001, 0500 and 1000 at the expected UIDs 2/501/1001. Apple Mail rendered the large-message body. This is bounded correctness evidence, not a throughput or UI-latency benchmark. |
| 2 MiB download in every client | Every client saved the attachment through its normal Save UI into a private QA directory. All three files were exactly 2,097,152 bytes with SHA-256 `91d3beb88a9b2f778a6c44a1c53b63d3c79931845a9aef84b3fb414610bd1938`, matching the original `bytes(range(256))*8192` payload. |
| Inline CID image | A further fresh multipart/alternative + multipart/related message used a local PNG and valid `cid:checkerboard@mail-engine.test` reference. All three visibly rendered the blue/orange checkerboard and Unicode HTML marker. No remote image service was used. |
| Opaque message/global | Apple Mail and Thunderbird displayed the outer body and `.eml` attachment. Outlook rendered the outer body but exposed no attachment controls on the final recheck. The exact rev1 server bytes and basic BODYSTRUCTURE pass independently; Outlook attachment access for this MIME type remains unqualified, with cause unclassified. |
| Continued international filename | All three exposed the complete decoded attachment filename, including Japanese text, an accented character, an em dash and a long repeated suffix split across RFC 2231 parameter continuations. Thunderbird shortened its compact label but its expanded attachment list retained the full filename. |

The two later MIME messages increased the retained folder to 1,006 memberships. Search qualification used Outlook’s Current Folder scope, Thunderbird’s native search/open-result workflow, and Apple Mail’s selected-mailbox search. Apple Mail’s Top Results repeated a result also shown in All Results; that UI presentation is not evidence of duplicate server memberships.

### Native control observations

A Thunderbird context-menu attempt did not commit a restore. Selecting the visible message card and using the native macOS Message menu succeeded; only the verified action is counted. Native window control also intermittently reported `cgWindowNotFound`, recovering after the maintainer brought Outlook forward. An initial Thunderbird folder-opening automation timed out; a later visible folder-row click opened the complete mailbox and subsequent exact marker reads succeeded. Independent authentication/selection/metadata fetch returned all 1,004 rows in 0.296 seconds during that investigation. After a further window-access interruption, the maintainer authorized a temporary bounded display-awake hold. Native testing resumed; the owned hold was verified and stopped at the end. No system sleep/security preferences were changed. These observations do not establish the cause of the control failures or an app responsiveness guarantee.

Outlook retained a “please sign in again” notification during successful fresh searches, moves and exact downloads. A new native reply then produced exactly one SMTP capture and one Sent membership with matching Message-ID and decoded HTML body, the added Unicode prefix and quoted original intact, a written reply journal, and no active drafts. The toast was dismissed and remained absent after Sync and a later native read. Its original cause remains unclassified; current successful authentication/submission and toast absence do not establish a root-cause fix.

## Native calendar boundary results

The same immutable resources in Engine Recurrence QA were read through trusted CalDAV by Apple Calendar and Thunderbird 162.0. Native times were 14:30–15:30 in Asia/Kolkata, corresponding to 09:00–10:00 UTC. Authenticated HTTPS GET retained each original hash; independent expansion through 2036 returned exactly the intended dates.

| Rule / boundary | Apple Calendar | Thunderbird 162.0 |
| --- | --- | --- |
| Monthly day 31, COUNT=4 | January 31, March 31 and July 31, 2027 displayed; February 28 and August 31 absent. | Same native observations. Server expansion additionally verified May 31. |
| Last weekday, COUNT=4 | January 29, February 26 and March 31, 2027 displayed. | Same native observations. Server expansion additionally verified December 31, 2026. |
| Bare yearly rule anchored February 29, COUNT=3 | February 29 in 2028 and 2032 displayed; 2036 absent. | **Client limitation:** All Events listed February 29, 2024, March 1, 2025 and March 1, 2026; February 29, 2028 was absent even after reload. |
| Equivalent yearly rule with explicit BYMONTH=2;BYMONTHDAY=29 | Both bare and explicit series displayed on February 29 in 2028 and 2032; 2036 absent. | Correct All Events rows for 2024/2028/2032; day views displayed 2028/2032, omitted 2036 and showed only the erroneous bare-rule event on March 1, 2025. **Verified workaround**, not a server rewrite. |

The [separate recurrence record](thunderbird-recurrence-limitation.md) includes the primary upstream case, reproduction and scope. The original bare rule remains unchanged; no automatic rule normalization, installed-client patch or claim about its bundled parser version is made.

## Additional independent regression cases

| Test | Behavior checked |
| --- | --- |
| Protocol 39 | Four rounds with three simultaneous authenticated sessions: two compete to MOVE the same UID into different folders while the third flags its neighbor. Exactly one destination membership survives, the neighbor is not retargeted, the stale UID is a no-op, and a recoverable restore allocates a fresh UID with exact bytes and stable UIDVALIDITY. |
| Protocol 40 | Multipart alternatives, a related inline PNG, valid Content-ID metadata and a long RFC 2231 international filename. Full original bytes, numeric section bytes, decoded attachment bytes, MIME headers and BODYSTRUCTURE metadata agree; PEEK retains unread state. |
| Protocol 41 | message/global is opaque under advertised IMAP4rev1: original/part/MIME bytes remain exact, BODYSTRUCTURE uses the basic MESSAGE/GLOBAL shape, and RFC822-only nested HEADER navigation is not invented. This does not advertise IMAP4rev2 or SMTPUTF8. |
| DAV 28 | Monthly day 31 skips invalid months without consuming COUNT; bare and explicit-selector yearly 29 February rules skip non-leap years; monthly BYDAY weekdays + BYSETPOS=-1 selects the last weekday. Expanded dates and positive/negative calendar-query matches agree, including non-leap March 1 rollover exclusions and post-COUNT boundaries, and raw GET remains exact. |

The first expanded full run passed the new cases but encountered a BrokenPipeError during S3 test 99 cleanup on a TLS socket invalidated by its intentional SIGKILL. The test body’s recovery checks passed. The harness now tags connections with the owned server generation and skips stale pre-restart sockets when cleaning folders; the disposable profile is still removed after stopping the replacement process. The original failed log is retained separately. The complete repeat passed. After the native leap-day finding, DAV 28 gained the equivalent explicit-selector rule and negative boundary queries; both complete DAV suites passed again.

| Verified-TLS suite | Result |
| --- | --- |
| IMAP/SMTP, filesystem | 38 passed, four S3-only skips; 42 discovered cases |
| IMAP/SMTP, local S3 | All 42 passed |
| DAV, filesystem | All 28 passed |
| DAV, local S3 | All 28 passed |

No runtime Rust or dependency changes were needed for these passing cases. The native/automated mail binary remains SHA-256 `fcc4e0207314ca6ded53b3119fb8685a713293668b74dba1e98d4f60100e73e5`. Native DAV fixtures use the retained PR #16 binary, whose DAV source remains identical; current automated DAV uses the mail binary above. The prior 23 Rust tests/formatting/Clippy results remain attributed to that unchanged runtime source. Private follow-up receipts retain current test/source hashes and suite logs; no new timed soak or third-party conformance-suite run is claimed.

## Pending qualification

Outlook message/global attachment access remains a documented client-specific edge case; all three native attachment paths are not claimed as passing. Thunderbird’s bare-rule leap-day and unexpected-outage flag limitations remain separately disclosed. They do not negate the passing server byte/recurrence checks or the explicitly tested client workarounds.

Native simultaneous conflicting moves, longer offline queues, additional calendar conflict UX and wider contact custom-label/group edits remain separate cases. This batch does not close the overall qualification issue or certify every client path. Scheduling/invitations, Outlook generic DAV support, Kurrier policy and SES remain outside the current implemented-feature qualification.

Primary format references: [RFC 2231](https://www.rfc-editor.org/rfc/rfc2231.html), [RFC 2392](https://www.rfc-editor.org/rfc/rfc2392.html), [RFC 3501](https://www.rfc-editor.org/rfc/rfc3501.html), [RFC 5545 §3.3.10](https://www.rfc-editor.org/rfc/rfc5545.html#section-3.3.10).
