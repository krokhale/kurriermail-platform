# DAV daily-use compatibility qualification

The subsequent [multi-client qualification](multi-client-compatibility.md) records native Thunderbird/Apple recurrence and contact round trips and the Thunderbird version-specific yearless-birthday fix.

Author-run local qualification for [#15](https://github.com/krokhale/mail-engine/issues/15), 18 December 2026, after the standalone foundation in PR #14. Private/shared collections remain generic; Kurrier defaults and SES are deferred. The [support matrix](dav.md) describes the protocol boundary. This milestone improves personal/shared storage and synchronization; it does not implement meeting scheduling or certify every DAV requirement.

## Changes and regressions addressed

- Calendar reports now support explicit format attributes, component/property projection, `novalue`, bounded expansion and recurrence-set limiting. Queries and expansion share one occurrence evaluator so moved, cancelled and ranged overrides agree with filtering.
- RRULE arithmetic still uses the existing OSS library. The engine generates nominal wall-clock candidates and resolves zones before applying COUNT. Nonexistent generated DST times are skipped without consuming COUNT; duplicate RRULE/RDATE/DTSTART occurrences are deduplicated. Tests cover RDATE periods, DATE UNTIL, detached exceptions, RANGE=THISANDFUTURE, long-running daily rules, floating/all-day dates and nominal durations across DST.
- Embedded VTIMEZONE observances now drive queries/expansion, including non-IANA identifiers and definitions overriding an IANA identifier. Collection/report timezones can supply the floating context. STANDARD/DAYLIGHT observances use bounded YEARLY rules and explicit dates.
- Calendar and address-book property/parameter predicates and text collations work, including grouped contact fields, per-property negation, CardDAV anyof/allof defaults and occurrence-specific calendar matching. Malformed filters fail on empty collections too.
- Collection dead properties preserve namespace, nested XML, attributes and language. Protected PROPPATCH attempts return per-property failures atomically. A resource URL cannot silently change its UID. Storage failures during multiget propagate rather than look like missing objects.
- Shared calendar color/order/default-alarm preferences belong to each member, including read grantees. They do not grant object writes or alter another member’s view. Owner-principal discovery is scoped to an existing grant. The additive `dav_grants.props` column is initialized for legacy tables and preserved in portable backups.
- Reports negotiate common vCard3/4 fields and projections while raw GET stays byte-exact. Tests cover photo binary/data URI, Apple/vCard4 groups, phone URI/text, preferences and yearless birthdays. Unknown fields are retained where representable; this is not universal conversion of every possible vCard type/extension.

## Native Apple Calendar

Used the existing synthetic CalDAV account over trusted `https://localhost:18443`, with an isolated **Engine Recurrence QA** calendar. No live event, invitation or production service was changed. The Mac’s display timezone was Asia/Kolkata; seeded DST series used America/New_York. Native observations were paired with independent verified-HTTPS reads/queries, rather than relying only on the app’s cache.

| Workflow | Native observation and independent result |
| --- | --- |
| Daily recurrence | Created a 09:00–10:00 series starting 18 December 2026, repeating daily ten times. Apple generated RRULE COUNT=10. |
| Single edit | Renamed only 19 December; Apple stored a RECURRENCE-ID exception while the original occurrence remained unchanged. |
| This and future | Renamed from 20 December using All Future Events. Apple split it into an original COUNT=2 resource and a new UID with COUNT=8, rather than emitting RANGE. Both resource shapes are committed as synthetic regression fixtures. RANGE is tested separately through independent clients. |
| Delete one occurrence | Deleted only 21 December; Apple persisted EXDATE. 22/23 December remained visible; independent queries excluded the deleted day. |
| Move one occurrence | On the current binary, moved the 19 December exception to 11:30–12:30. Its RECURRENCE-ID stayed 09:00. Independent old-window query excluded it and new-window query included it. |
| Offline edit/restart | Stopped only the owned synthetic DAV process. Calendar saved a renamed 22 December exception locally. After restart/refresh, independent stored bytes contained the new RECURRENCE-ID exception. 23 December retained the future-series title. This is short-outage reconciliation evidence, not a long offline-duration guarantee. |
| All-day | Native-created all-day resource retained DATE boundaries. A separate daily all-day series rendered on 14/15 March 2027 across DST and was absent on 16 March after COUNT=3. |
| Normal weekly DST | A New York 09:00 weekly series rendered at 19:30 IST on 7 March and 18:30 IST on 14/21 March. It was absent on 28 March after COUNT=3. Independent expansions returned 14:00Z before DST and 13:00Z after. |

### Known Apple nonexistent-time difference

A separate New York 02:30 weekly series started 7 March 2027 with COUNT=3. The 14 March local 02:30 does not exist. Apple Calendar rendered it at 03:30 and exhausted COUNT on 21 March. Independent server queries/expansions skipped 14 March and included 28 March as the third valid occurrence. RFC 5545 section 3.3.10 requires invalid generated local times to be ignored without consuming the count.

This is a reproduced native-client disagreement, not a completed compatibility claim. The engine preserves the canonical rule instead of rewriting stored data to emulate Apple’s local expansion. Recurrences landing inside the spring-forward gap require care in Apple Calendar. Normal valid-time weekly and all-day DST cases above agree. Other Apple versions/iOS have not been qualified.

## Native Apple Contacts

Used the existing scoped synthetic address-book account, with fresh unique contact UIDs to avoid cross-account unification. Contacts rendered a stored vCard4 through report negotiation: phone `+1 (555) 010-0100` and yearless birthday **16 April**, without exposing the internal omit-year sentinel. A native note edit persisted as vCard3 with the same UID, phone and omit-year birthday.

The first one-pixel test PNG had an invalid IDAT checksum and was discarded by the client. It was replaced with a generated checksum-valid 128×128 checkerboard, now committed as a disposable fixture. Both the updated card and a fresh vCard4 contact rendered that image. Editing the fresh contact in Contacts retained its PHOTO, birthday and phone in independent server reads. Image import/rendering and photo retention were observed; native image resizing is not asserted to be byte-identical.

Contacts does not provide the Calendar refresh command. The synthetic account was reconnected during testing; fetch was briefly set to Every minute to observe the fresh import, then restored to Automatically. No default-account or private-account setting was changed. These are polling/reconnect observations, not push-latency guarantees. The foundation’s engine-owned list/group and offline-contact evidence remains in [DAV setup](dav.md).

## Independent checks

All checks passed against the same runtime binary:

| Check | Result |
| --- | --- |
| Formatting / Clippy | `cargo fmt --check`; Clippy all targets with warnings denied |
| Rust | 22 passed, including legacy grants migration and custom-zone/recurrence cases |
| DAV verified HTTPS | 27 filesystem and 27 local S3 cases passed |
| Combined IMAP/SMTP/DAV regression | 35 filesystem passed, four S3-only skips; all 39 local S3 passed |
| Timed DAV lifecycle | Requested 900 seconds; elapsed 909.953 seconds including setup/cleanup; 196 cycles passed |
| Fault/recovery counts | 39 storage outages, 28 lost storage replies, 24 hard server restarts, 19 verified portable snapshots |
| Cleanup | Owned disposable profiles and local S3 objects removed successfully |

The lifecycle runner checks recurrence expansion, exact reads, conditional conflicts, sync tombstones, shared access/revocation and access retained after owner disable. It injects local storage faults and verifies retry/restart/recovery. Its source/binary hashes are checked again at completion. An earlier short preflight was intentionally interrupted for source layout cleanup; it is not the timed pass.

Binary SHA-256: `f653a4510695870005fa5a937f380580524947fa146fb9290038aa94f3092bbc`.

Private receipts retain per-source hashes, check durations, native synthetic bytes/proofs and lifecycle counters. Credentials, database files, keys and screenshots are outside Git. The committed Apple-generated ICS fixtures contain no attendees, organizers, personal addresses or credentials. This is local single-process development evidence, not hosted throughput, provider durability, universal client support or full RFC certification.

Reproduce independent tests with the trusted local TLS and disposable profile setup in [DAV setup](dav.md):

```sh
python3 tests/dav.py --binary target/debug/mail-engine --cert "$MAIL_ENGINE_TLS_CERT" --key "$MAIL_ENGINE_TLS_KEY" --ca /path/to/trusted-rootCA.pem
python3 tests/dav_soak.py --binary target/debug/mail-engine --cert "$MAIL_ENGINE_TLS_CERT" --key "$MAIL_ENGINE_TLS_KEY" --ca /path/to/trusted-rootCA.pem --s3-profile /private/local-s3-profile.json --duration 900 --report /private/dav-lifecycle.json
```

The S3 lifecycle profile must point to a disposable local endpoint. Without it the runner exercises filesystem storage and omits injected S3 faults. Never point test profiles at production data.

## Remaining boundary before integration

Personal/shared calendar and contact storage/sync now has the native and independent evidence above. Remaining extensions include VALARM component time-range queries, multiple arbitrary component-range filters, broader vCard semantic conversion, VTODO/VJOURNAL, full WebDAV locking/ACL/If/date conditions, scheduling inbox/outbox, invitations/attendee replies, free-busy and push. Calendar scheduling metadata can be stored without implying a scheduling service. Public hosting, quotas, longer/multi-device qualification and integration policy remain separate work. SMTP still captures only synthetic local submissions; SES and Kurrier adapters are untouched.

Normative references: [CalDAV RFC 4791](https://www.rfc-editor.org/rfc/rfc4791.html), [CardDAV RFC 6352](https://www.rfc-editor.org/rfc/rfc6352.html), [iCalendar RFC 5545 §3.3.10](https://www.rfc-editor.org/rfc/rfc5545.html#section-3.3.10), [vCard RFC 6350](https://www.rfc-editor.org/rfc/rfc6350.html). Existing library versions and their role are recorded in [dependencies](dependencies.md).
