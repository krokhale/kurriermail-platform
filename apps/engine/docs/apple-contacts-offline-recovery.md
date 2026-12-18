# Apple Contacts recovery and unchanged-credential queue

Follow-up to merged PR #21, based on main `de5c509`, tracked by [#17](https://github.com/krokhale/mail-engine/issues/17). The original [pending reconnect observation](apple-contacts-reconnect-observation.md) is retained historically. All accounts and resources used here are synthetic on the existing trusted loopback TLS service. Kurrier, SES, scheduling and production configuration are unchanged.

## Recovered original queue

The two previously pending Apple contact uploads reached canonical storage after repairing the native test account's sign-in. Independent GET confirmed the intended notes, Japanese phone label, Billing email label, February 2016 anniversary and yearless February 28 birthday. The previous eight-resource batch therefore eventually reached **eight of eight uploads**, rather than remaining at its original six-of-eight observation. No card was imported from the backup, replaced through an admin PUT, or recreated to produce that result.

The original first Apple card had cached the intermediate representation containing a hidden 2020 legacy anniversary and a visible Apple date pair. Its native write retained the hidden date while changing the visible date to 2016. The final engine explicitly rejects ambiguous vCard4 conversion of that old card, while raw GET and vCard3 preserve both fields. This is the existing documented legacy conversion boundary; successful queue replay does not mean the engine silently repaired those old aliases.

A separate control card fetched from the final single-date projection displayed February 29, 2020 in Apple Contacts. A native edit changed it to February 29, 2016. GET retained the native write, and a negotiated vCard4 REPORT contained exactly one updated anniversary with PREF=1, with no old 2020 anniversary. This closes the previously pending fresh-projection native date writeback case. Custom preference parameters are retained; the first private verifier was corrected to accept them instead of requiring a parameter-free line.

## Sign-in diagnosis and tested repair

Scoped macOS CardDAV sync summaries identified HTTP 401 failures during the earlier reconnect. Independent verified-TLS requests with the current credentials succeeded. macOS Internet Accounts' password verification also attempted a URL without port 18443, failed to connect at the implicit default HTTPS port and displayed the generic inability-to-verify message. The Contacts server settings separately displayed localhost, SSL and port 18443. A generic password-error dialog alone would not distinguish these failures.

The tested recovery used the **existing account**, kept its username, selected book, SSL, principal identity and grants, entered the explicit server address `https://localhost:18443` in Contacts' Server Settings, and refreshed its saved sign-in using the already current credential. Account discovery/connection verification then succeeded on port 18443 in macOS logs. A normal Contacts quit/reopen established successful native uploads and a fresh control-card download. No password was rotated in this follow-up, and no account, cache, keychain item, pending edit or trust exception was deleted.

The prior refresh had not established valid saved authentication. The existing setup instructions already required the explicit scheme/host/port for this native test account; the same detail mattered during refresh. This is an observed recovery sequence on this Mac, not a universal macOS diagnosis or a promise that every password dialog has the same cause. Other old synthetic account instances still produced independent authentication errors; those messages must not be mistaken for failure of the recovered Carol account. Personal and live Kurrier/Baikal accounts were not changed.

For custom-port setup or sign-in refresh, preserve the full scheme/host/port in the address and verify an actual download and upload after native verification. Do not infer synchronization from a masked password field or from changing a preference within an open panel. Preserve pending local cards before attempting account repair; account deletion is not part of this tested path. Apple's [CardDAV account configuration](https://developer.apple.com/documentation/devicemanagement/carddav) distinguishes host, port, username and SSL settings; that documentation does not establish the cause of this native UI behavior.

## Fresh fixed-credential outage

Two fresh final-build vCard4 contacts were independently seeded, downloaded into Apple Contacts and inspected before stopping the service. The baseline verified full/yearless anniversaries, a yearless birthday, Unicode phone label, custom email label, separate Launch Day date and notes. Server credential-file bytes and principal authentication state were fingerprinted before the test.

During the outage Apple saved these changes locally:

| Contact | Native queued changes |
| --- | --- |
| First | Anniversary 2020 → 2016; phone label `担当 — QA` → `サポート — QA`; Unicode note. |
| Second | Yearless February 29 birthday → February 29, 1988; yearless anniversary February 29 → February 28; email label Project QA → Billing QA; note. |

A normal Contacts quit/reopen while the service was still stopped preserved both cards' intended dates, labels and notes. A private export of exactly the two synthetic cards was also verified. The complete queue was held for **911.949 seconds**; the full outage was **987.581 seconds** (about 16½ minutes). No credential, account setting or resource changed during that hold. Independent inventories cover every DAV object, not just the edited cards.

After recovery, both canonical resources were still unchanged in the immediate snapshot and at **134.735 seconds** after restart. A normal Contacts quit/reopen then replayed both intended edits, with **no sign-in, account toggle, preference change, import or direct replacement PUT**. Both fresh cards passed negotiated vCard4 verification: exactly one updated anniversary, correct full/yearless birthday, correct label-to-phone/email association, queued note, separate Launch Day and unknown extension retained, one canonical object per UID, and GET bytes/ETags unchanged by REPORT reads. Credential file and principal authentication fingerprints stayed identical to the baseline throughout.

Apple also downloaded a newly seeded post-recovery control. Its displayed N-derived name was Batch5 Apple Contact 3, with the control's unique email/note. Thunderbird's native Synchronize received both edited cards and that control, displayed both queued notes and the second card's February 29, 1988 birthday. This does not claim Thunderbird displays Apple's custom labels or X-ABDATE anniversaries; those existing limitations remain separate.

**Retry boundary:** automatic replay was not observed within the 134.735-second window; normal app restart is part of this passing recovery path. This does not establish permanent failure of automatic retry or a maximum backoff. It does establish that the queue survived a 16½-minute outage and offline app restart, then replayed without changing credentials or account settings. No engine behavior change was needed for that result.

## Evidence and boundaries

The outage and native edits run on the unchanged merged binary SHA-256 `040f64780c96099a7d5398a62046d2544fa9fb50f8d9ca037869477c2498f022`. Temporary report diagnostics were built from a private source copy and used only before the measured outage to confirm the correct collection/current sync token. They logged report metadata, no passwords or card contents, and were removed from the serving path before the baseline. A private verifier hit a startup-readiness race during preflight; it was corrected by checking verified-TLS readiness before recording the actual baseline/outage. That preflight was retained separately and is not counted in the measured queue. The final private verifier was also corrected to compare canonical ETags rather than transient HTTP Date headers.

Prior automated validation remains attributed to merged PR #21: 23 Rust tests, 38 filesystem protocol passes plus four S3-only skips, all 42 S3 protocol cases and all 33 DAV cases per backend. This follow-up's new native results are distinguished from those prior suite runs. No new full conformance, multi-hour/day queue, conflicting offline editor, queued create/delete, iOS or public deployment guarantee is inferred.

Private receipts retain the immutable credential fingerprints, canonical GET/REPORT versions, normal-restart observations, two-card queue export, scoped diagnostic summaries and exact timing/runtime hashes. No credentials or personal data are committed. Client-specific limitations remain in the [separate index](client-limitations.md).

Cleanup verified the account remained enabled, retained `https://localhost:18443`, and showed Automatically fetch after closing/reopening its preferences. The initial follow-up inspection had still shown Every minute despite the prior batch’s restoration claim; that earlier cleanup observation was incomplete. This follow-up verifies the persisted value explicitly. The owned display-awake process is stopped and absent, both clients remain online, and the exact merged DAV runtime remains serving only loopback.
