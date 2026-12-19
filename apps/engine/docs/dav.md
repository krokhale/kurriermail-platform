# Standalone CalDAV and CardDAV

Standalone foundation [#13](https://github.com/krokhale/mail-engine/issues/13), extended by the daily-use compatibility milestone [#15](https://github.com/krokhale/mail-engine/issues/15), 18 December 2026. See the [recurrence and compatibility qualification](dav-compatibility.md) for current native evidence and known client differences. Verified HTTPS on loopback, synthetic data only. Both private and explicitly shared collections work. Kurrier provisioning defaults, SDK, billing, SES, Baikal migration and combined Apple account registration remain open. This is a working storage/sync foundation with native Apple evidence, not full RFC conformance or a hosted release.

## Identity and persistence

A principal authenticates using the existing synthetic account credential across IMAP, SMTP and DAV. Each DAV collection has an owner and explicit per-principal read or write grants. A calendar/address book is independent of the person's mailbox. A shared mailbox assignment does not implicitly share personal contacts or events.

`dav-init` is an explicit development convenience that creates an owned calendar and address book if missing. It does not establish Kurrier defaults. HTTP collection creation and CLI grants also support additional private/shared collections. Only owners manage grants, canonical collection properties or collection deletion. Members, including read grantees, can set their own calendar color/order and default-alarm preferences without obtaining resource-write rights. Write grantees can edit resources; read grantees cannot. Disabling an owner preserves resources and the other members' grants.

Four metadata tables hold collections/properties, grants, objects and versioned changes/tombstones. Resource bytes use the same immutable SHA-256 storage abstraction as mail. An authenticated authorized write publishes and verifies the blob before its immediate SQLite transaction; the transaction checks access again, enforces UID uniqueness and HTTP conditions, changes the object and records its sync version atomically. Rejected writes can leave unreferenced blobs; there is no garbage collector. Original ICS/vCard bytes, folding, photos and unknown properties are retained on storage and raw GET. Negotiated report conversions/projections are computed separately; they do not rewrite the stored object. The additive `dav_grants.props` column holds per-member preferences; existing DAV databases acquire it on open.

Authentication is checked for each HTTP request, including keepalive requests. Grant checks happen in the storage operation. `disable-account` is a local administrative, whole-principal switch, not a workspace-membership/device-password API. Established DAV requests after revocation fail authentication; IMAP checks each command and polls authorization during IDLE (one-second check interval for separate-process CLI changes); SMTP checks each command and rechecks before capturing DATA. An operation already committed before revocation remains committed. In-flight reads are not retroactively recalled. Device credentials, separate service scopes, workspace membership and shared-mailbox authorization still need the later integration contract.

## Protocol support matrix

| Surface | Working behavior | Deliberate limits / follow-up |
| --- | --- | --- |
| Transport/auth | HTTPS HTTP/1.1; Basic authentication inside TLS; shared account credentials; bounds/timeouts; fixed-category diagnostics | Loopback only. No OAuth, public listener, TLS automation or hosted rate-limit service |
| Discovery | Well-known CalDAV/CardDAV redirects, current-user-principal, principal URL, calendar/address-book home sets, resource types and privileges, supported reports, ETag/ctag/sync token, calendar color/order | Separate native Calendar/Contacts setup. No promise of Calendar/Contacts switches in a generic IMAP account; no public SRV/TXT deployment |
| DAV operations | OPTIONS, PROPFIND Depth 0/1, atomic collection PROPPATCH, MKCALENDAR/extended MKCOL, GET/HEAD, PUT, DELETE, object COPY/MOVE | Omitted Depth means infinity and is rejected with finite-depth error. Namespaced collection dead properties preserve structured XML/attributes; protected changes return 403 with other operations marked 424 and no partial commit. No LOCK/UNLOCK, collection COPY/MOVE, arbitrary resource dead properties or full WebDAV ACL interface |
| Conditions | Strong hash ETags; If-Match; weak-comparison If-None-Match; conditional GET/HEAD; atomic stale-write conflicts | No general WebDAV If/lock-token or date-condition implementation |
| Sync | Durable collection tokens, initial and incremental sync-collection, deletion tombstones, multiget; restart and portable recovery | No token-history pruning/retention policy, push service, result pagination or distributed change feed. Bounded results fail explicitly rather than truncate |
| Calendar data | VCALENDAR 2.0, VEVENT, alarms and unknown properties preserved, UID checks, bounded format validation | No VTODO/VJOURNAL/free-busy collections or METHOD scheduling objects |
| Calendar query/data | Component/property/parameter predicates; VEVENT time ranges; RRULE/RDATE/EXDATE, RDATE periods, moved/cancelled overrides and RANGE=THISANDFUTURE; bounded expansion, recurrence-set limiting and component/property projection; UTC/floating/IANA and embedded custom VTIMEZONE; nominal durations across DST | One VEVENT component time-range per query; no VALARM component time-range evaluation or general arbitrary component-range combinations. Embedded observance rules support YEARLY RRULE/RDATE forms. See the native nonexistent-time difference below |
| Contacts | vCard 3.0/4.0 storage and report negotiation, property projection including grouped names; property/parameter predicates, anyof/allof, photos, group/member data, phone/preferences and common birthday conversion | Report default is vCard3; raw GET retains stored format. Common conversion is not universal semantic equivalence for every vCard extension/type. Unrepresentable text dates fail explicitly. No separate group-management API or cross-book search index |
| Text matching | i;unicode-casemap (Unicode titlecase plus NFKD), i;ascii-casemap, i;octet; contains/equals/prefix/suffix/negation | CalDAV/CardDAV filters with per-property negation; no complete filter grammar/conformance claim |
| Sharing | Explicit read/write/revoke grants, private isolation, shared canonical resource, unchanged other-member access after owner disable | Per-member appearance/default-alarm preferences and scoped owner-principal discovery work. No DAV sharing invitations, delegation/proxy extensions or automatic workspace provisioning |
| Scheduling | Personal/shared calendar storage and synchronization | No scheduling inbox/outbox, iTIP/iMIP invitation delivery, attendee responses, free-busy service, push or external meeting sends |

Resource limit: 8 MiB; XML control bodies 1 MiB/10,000 nodes; format input 32,768 physical lines, 1,024 components and depth 16. Recurrence results are bounded at 10,000 and report an explicit limit error. Nominal candidate work is bounded at 500,000 per rule, custom timezone transitions at 40,000, and materialized recurrence/report work at practical memory budgets. High-frequency or very old rules can exceed these limits; errors do not imply a truncated successful result. Query/multiget responses have practical in-memory limits; large-scale qualification, hostile-input review and a complete RFC requirement audit remain future release work. Format validation is intentionally partial; it is not a full iCalendar/vCard semantic validator. Some structurally valid data may be stored but require an unsupported query error for evaluation.

Calendar-data accepts explicit text/calendar version 2.0, component/property selection, `novalue`, `expand` and `limit-recurrence-set`. Address-data accepts text/vcard version 3.0/4.0 and property selection; omitted version selects 3.0. Common mappings include binary photo/data URI, Apple group/member extensions, phone URI/text, preferences, yearless birthdays via Apple’s omit-year extension, and supported anniversary dates via Apple’s grouped date/label pair. The omit-year sentinel must match the stored year. A standard ungrouped vCard4 anniversary has one editable vCard3 date projection; conflicting legacy aliases fail vCard4 conversion explicitly rather than selecting a date. See the [date/label boundaries and native evidence](dav-offline-dates-labels.md). Unknown fields are retained where representable. These report representations have their own folding/serialization; raw GET remains byte-exact. Less common vCard properties and version-specific semantics remain qualification work.

## Run locally

Use the existing trusted development TLS setup and synthetic account creation described in the [README](../README.md). Keep password input, credentials, TLS keys and data outside Git.

```sh
# Prompt securely and initialize an existing synthetic account's DAV collections.
python3 scripts/dav-admin.py target/debug/mail-engine init demo@mail-engine.test

# Run DAV only on verified HTTPS localhost:18443.
MAIL_ENGINE_DAV_ADDR=127.0.0.1:18443 target/debug/mail-engine serve-dav

# Or start IMAP, SMTP and DAV together with the same store and credentials.
MAIL_ENGINE_DAV_ADDR=127.0.0.1:18443 target/debug/mail-engine serve

# Grant access explicitly; the helper prompts for the owner's password.
python3 scripts/dav-admin.py target/debug/mail-engine grant owner@mail-engine.test COLLECTION_ID member@mail-engine.test read
python3 scripts/dav-admin.py target/debug/mail-engine grant owner@mail-engine.test COLLECTION_ID member@mail-engine.test write
python3 scripts/dav-admin.py target/debug/mail-engine grant owner@mail-engine.test COLLECTION_ID member@mail-engine.test revoke
```

The underlying commands are `dav-init LOGIN` and `dav-grant OWNER COLLECTION TARGET read|write|revoke`, with passwords on stdin. `disable-account LOGIN` is local administration and requires no client password. Do not expose these commands as an unauthenticated API.

Discovery starts at `/dav/`. Normal homes are `/dav/calendars/PRINCIPAL_ID/` and `/dav/addressbooks/PRINCIPAL_ID/`; resources have stable owner/collection IDs. Granted collections appear in the member's discovery view and retain the same underlying data/UID namespace.

For clients selecting only one book per account, use the explicit account URL `/dav/addressbook-accounts/COLLECTION_ID/`. It exposes a scoped principal/home/resource URL view of one existing book. The alias grants no new rights, stores no new copy, keeps the same ETag/sync token and checks access on every operation. Removing a grant makes the alias unavailable immediately.

## Native Apple observations

Observed on this Mac on 18 December 2026, using only dedicated synthetic accounts and the already trusted localhost certificate. Private evidence remains outside Git.

- Calendar: Other CalDAV Account → Advanced, localhost, port 18443, SSL, server path `/dav/`. Discovered both an owned personal calendar and another principal's explicitly shared calendar. Rendered both seeded events, created a personal event, and edited the shared event. Independent SQLite/blob reads confirmed both native writes.
- Contacts: Other Contacts Account → Advanced worked using server address `https://localhost:18443`, SSL and explicit server path. Bare `localhost` in this account-creation form failed verification before an HTTP request reached the server; recording the actual working URL matters.
- Custom-port sign-in refresh also required the explicit `https://localhost:18443` address in the tested account. Bare-host verification attempted the default HTTPS port and failed; a completed native refresh plus normal restart recovered pending uploads. Verify a real upload/download after refresh rather than assuming a masked password field proves authentication. See the [recovery and fixed-credential outage record](apple-contacts-offline-recovery.md).
- The broad Contacts account selected one shared book. A fresh account using `/dav/addressbook-accounts/COLLECTION_ID/` synchronized its selected private book while that principal also had another shared grant. Do not assume macOS Contacts presents every address book under one generic account. Fastmail documents a similar macOS client constraint in its [shared-contact setup guide](https://www.fastmail.help/hc/en-us/articles/360060590913-Sharing-contacts-on-other-devices).
- Contacts rendered the private seed, edited its name, created an engine-owned list/group and created a new card inside that list. Independent blob reads confirmed the edited card, newly created card and group resource. New Card from an All-account view used the app's existing default instead of the selected DAV account; that disposable test card was removed. The default account setting was left unchanged. Selecting an engine-owned list kept creation in the intended book.
- With only the synthetic DAV server stopped, Contacts saved an edit locally. Restarting the server allowed the native queued edit to sync; independent engine bytes contain the offline change. A separate external deletion of the saved synthetic seed was reconciled after reconnecting only that test account; the independently created contact remained. The seed was restored with its exact saved bytes. This is reconnect reconciliation, not push/instant-refresh evidence.

The [compatibility qualification](dav-compatibility.md) adds native daily recurrence creation, single/future edits, one-occurrence deletion, moved times, an offline recurring exception, DST/all-day rendering and a vCard4 birthday/phone edit. Apple Calendar shifts a generated nonexistent 02:30 DST occurrence and consumes COUNT; the engine skips it under RFC 5545. This known client difference prevents a claim of perfect native agreement.

No existing live Baikal/Kurrier account, private contact/calendar item, invitation or production service was edited. Native evidence covers this Mac and these workflows, not all iOS versions, meeting scheduling, long offline periods or production capacity.

## Independent verification

```sh
python3 tests/dav.py --binary target/debug/mail-engine --cert "$MAIL_ENGINE_TLS_CERT" --key "$MAIL_ENGINE_TLS_KEY" --ca /path/to/trusted-rootCA.pem
# Add --s3-profile /private/path/to/synthetic-local-s3-profile.json for local S3.
```

The suite provisions disposable profiles, credentials and private/shared collections, and uses Python's independent verified-HTTPS/XML client. Thirty-three cases cover discovery/auth, exact bytes, atomic conflicts, sync/deletions/restart, private/shared read/write/revoke, multiget, RRULE/EXDATE and moved exceptions, DST/all-day boundaries, Unicode matching, photos/groups, copy/move/properties, account disable and complete backup/restore. The owner-disable case compares every row of principals and all four DAV tables after restore, including grants and tombstones. Response-budget tests verify raw large resources remain available when XML-escaped query, multiget or sync output exceeds the 32 MiB report budget. Both filesystem and local S3 paths are exercised. Additional cases qualify projections/negotiation, structured atomic properties, scoped owner discovery and member preferences, ranged overrides, actual Apple-generated fixtures, custom zones, DST gap COUNT, validation on empty collections, recurrence-set limiting and preference backup/restore.

The complete mail suite runs with all three listeners enabled. Its new case revokes a credential with established DAV keepalive, normal IMAP, IMAP IDLE and SMTP connections plus SMTP DATA already open: DAV returns 401, IMAP closes, SMTP denies control commands, and DATA is not captured. Unaffected accounts continue working. SMTP remains capture-only.

## Standards and OSS approach

The engine owns resource authorization, transactions and sync semantics. It uses hyper/hyper-util/http-body-util for HTTP transport; roxmltree for namespaced XML; ical for bounded format parsing; rrule and chrono-tz for recurrence/timezone calculations; Unicode libraries for the specified text collation. Exact selected versions/licenses are in [dependencies](dependencies.md). No Baikal, Dovecot, Stalwart or Apple server implementation code was copied.

Normative references: [WebDAV RFC 4918](https://www.rfc-editor.org/rfc/rfc4918.html), [CalDAV RFC 4791](https://www.rfc-editor.org/rfc/rfc4791.html), [CardDAV RFC 6352](https://www.rfc-editor.org/rfc/rfc6352.html), [iCalendar RFC 5545](https://www.rfc-editor.org/rfc/rfc5545.html), [vCard RFC 6350](https://www.rfc-editor.org/rfc/rfc6350.html), [sync RFC 6578](https://www.rfc-editor.org/rfc/rfc6578.html), [discovery RFC 6764](https://www.rfc-editor.org/rfc/rfc6764.html), [Unicode collation RFC 5051](https://www.rfc-editor.org/rfc/rfc5051.html) and [HTTP conditions RFC 9110](https://www.rfc-editor.org/rfc/rfc9110.html). These guide the implementation; the limits above prevent a claim of complete conformance.

Final author-run checks and the timed DAV lifecycle result are recorded in [compatibility qualification](dav-compatibility.md). The earlier foundation binary/check counts are historical evidence for PR #14, not the attribution for this build.
