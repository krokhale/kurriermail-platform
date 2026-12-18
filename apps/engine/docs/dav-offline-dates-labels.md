# Longer DAV queues and contact dates/labels

Follow-up to merged PR #20, based on main `0d55d07`, tracked by [#17](https://github.com/krokhale/mail-engine/issues/17). This record separates server regressions, observed native results and incomplete qualification. [Client limitations and unresolved observations](client-limitations.md) remain separate. Kurrier, SES and scheduling are unchanged.

**Subsequent recovery:** both originally pending Apple uploads eventually reached canonical storage, and a fresh single-date projection passed native edit/writeback. The [recovery follow-up](apple-contacts-offline-recovery.md) preserves that evidence and the unchanged-credential retest separately from this batch’s original six-of-eight result.

## Date representation fixes

The prior conversion represented a standard vCard4 ANNIVERSARY only as X-ANNIVERSARY in vCard3. Apple Contacts did not display that field in the prior batch. The engine now supplies the grouped X-ABDATE and Apple anniversary label pair for supported dates, allocating an unused ITEM group without disturbing custom phone/email/date groups. Apple visibly displayed the seeded leap-day anniversary and allowed changing its year in the native editor. This corrects a server representation gap; it is not evidence that Apple cannot edit anniversaries.

For an ungrouped standard vCard4 ANNIVERSARY, its negotiated vCard3 representation contains one editable date pair, without a redundant hidden X-ANNIVERSARY fallback. A regression actually changes the date, writes the negotiated representation conditionally, and requests vCard4 again: it contains the updated anniversary once, with no stale prior date. Full and yearless leap-day cases, Unicode labels, a separate custom date and unknown properties are covered. Raw GET bytes and canonical ETags remain independent of read-only REPORT conversion.

Apple's omit-year parameter is honored only when its sentinel equals the stored year. A real leap year such as 1988 or 2020 must remain a full date even if a client leaves the old sentinel parameter attached. Known date VALUE parameters normalize on conversion to vCard4; text dates are not reinterpreted as numeric dates and fail conversion to vCard3 explicitly.

Legacy vCard3 ANNIVERSARY/X-ANNIVERSARY resources can also receive a read-only Apple alias. Their original fields remain available, and raw GET is unchanged. This path is narrower than the single representation produced from standard vCard4: if an old client/cache submits conflicting legacy and Apple dates, vCard4 conversion returns **403 supported-address-data**, rather than silently choosing a date. The original stored bytes remain readable. An existing Apple date pair is not duplicated from a stale fallback. This is an explicit conversion boundary, not automatic repair of every old card/cache. Grouped metadata variants and arbitrary custom dates/labels are not universally converted into standard anniversary semantics.

The standardized anniversary field and date forms follow [RFC 6350](https://www.rfc-editor.org/rfc/rfc6350.html#section-6.2.6). The Apple date/label convention and collision-free group approach were checked against the primary [sabre/vobject converter](https://github.com/sabre-io/vobject/blob/master/lib/VCardConverter.php) and its [conversion tests](https://github.com/sabre-io/vobject/blob/master/tests/VObject/VCardConverterTest.php). No dependency or upstream implementation was copied into the engine.

## Measured native queue

Eight separate synthetic resources were fetched before stopping the owned loopback-only DAV server: two events and two contacts per client. Native editors saved the local changes while the service was unavailable. The total outage was **961.725 seconds** (about 16 minutes); all eight queued resources were held for **658.953 seconds** (about 11 minutes) before restart. Independent metadata/blob inventories proved every server resource remained unchanged during the outage. No peer concurrently edited these cards.

Apple Contacts and Thunderbird were normally quit/reopened during the outage. Their intended local dates, labels, notes and queued Calendar titles survived. Thunderbird restarted online under its existing startup behavior and showed a modification error while the service was still stopped. It was returned to explicit Work Offline, then reconnected after service recovery. All four Calendar edits eventually replayed, including one Thunderbird event that remained pending in the first snapshot; the initial error is not treated as permanent loss.

| Native path | Independent result after reconnect |
| --- | --- |
| Apple Calendar, two events | Both queued titles and intended notes reached the server; original UID/time retained. |
| Thunderbird Calendar, two events | Both queued titles reached the server, including the initially pending event after another native synchronization. |
| Thunderbird Contacts, first card | Full February 29, 1988 birthday and queued note reached the server. The vCard4 REPORT retains the real year. |
| Thunderbird Contacts, second card | A natively added February 29, 2024 anniversary, changed phone and queued note reached the server; the birthday remains yearless. |
| Apple Contacts, first card | Local anniversary changed from 2020 to 2016, custom phone label changed to `サポート — QA`, and Unicode note persisted through restart. **Not uploaded at final observation.** |
| Apple Contacts, second card | Local yearless birthday changed from February 29 to 28, email label changed to `Billing QA`, and note persisted through restart. **Not uploaded at final observation.** |

Thus **six of eight** resources reached canonical storage. The two Apple Contacts resources remain unchanged on the server; their intended edits are still visible locally and preserved in a private two-card vCard export. A fresh post-restart control contact also did not appear in that account, so the outstanding result concerns account synchronization more broadly than those two edited fields. Account-specific reconnect, normal application restart and a temporary one-minute fetch interval did not establish recovery. No cache purge, account removal or forced replacement PUT was used to manufacture a pass.

The three synthetic DAV credentials were refreshed before the measured outage following accidental inclusion in a private diagnostic response. Old credentials return 401; current credentials return 207 with the same principals, grants and object bytes. Native account credential refresh is a confounding factor for the Apple Contacts result. The cause is unclassified: neither a server defect nor an inherent Apple limitation is established. See the [separate unresolved observation](apple-contacts-reconnect-observation.md). A native edit/write round trip of the fresh final single-date projection remains pending; the automated regression is passing evidence for that conversion, not a substitute for this native test.

## Validation and attribution

The final source passed formatting, Clippy on all targets with warnings denied, and **23 Rust tests**. Verified-TLS protocol suites passed **38 filesystem cases plus four S3-only skips**, and **all 42 local S3 cases**. Verified-TLS DAV suites passed **all 33 cases on each backend**. DAV 29 now expects the single Apple date representation; 30–33 add actual date edits, group/label preservation, sentinel matching, legacy read-only aliases and ambiguous legacy rejection. Current source and test hashes match the retained final receipts.

The native DAV profile initially cached an intermediate date projection containing both legacy and Apple aliases. A disposable edit probe exposed stale duplicate dates; the final build removes that redundant fallback for standard vCard4 and rejects ambiguous legacy conversion. The service resumed on the final binary SHA-256 `040f64780c96099a7d5398a62046d2544fa9fb50f8d9ca037869477c2498f022`. Automated suites ran against this final binary. Native observations beginning on the intermediate projection are not mislabeled as a complete fresh-cache final-build qualification. The mail process retained its previously qualified runtime; no native SMTP submission was added in this batch.

Private receipts retain deployment and source hashes, outage inventories/timestamps, all intermediate/final GET and REPORT snapshots, the alias edit probe, local queue export and validation logs. No credentials, personal contacts, messages or private native files are committed. The temporary display-awake process was stopped; Contacts' fetch setting was restored to Automatically with the test account enabled. Thunderbird was left online and its existing synthetic mail sign-in refreshed without saving a new password. The owned loopback services remain available.

Multi-hour/day queues, queued DAV creates/deletes, conflicting offline edits, Apple Contacts reconnection and fresh-cache native date writeback still need qualification. Passing these narrower cases does not certify every client, arbitrary extension or Internet deployment.
