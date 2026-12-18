# Thunderbird bare yearly leap-day limitation

Recorded during post-PR #18 qualification with Thunderbird 162.0 and Apple Calendar on macOS 27.3, using the same synthetic CalDAV account and immutable resources over trusted HTTPS. The unrelated [unexpected-outage flag limitation](thunderbird-offline-limitation.md) has its own record.

## Reproduction and independent control

Create a timed series anchored at February 29, 2024, 09:00 UTC, with `RRULE:FREQ=YEARLY;COUNT=3`. Thunderbird’s All Events list showed February 29, 2024, then **March 1, 2025 and March 1, 2026**. Its day view omitted February 29, 2028 even after reloading calendars. The series had been fetched; this was not merely an empty cache.

Apple Calendar displayed the same resource on February 29, 2028 and 2032 and omitted February 29, 2036 after COUNT was exhausted. Independent server expansion returned exactly February 29 in **2024, 2028 and 2032**, with the canonical GET hash unchanged. Filesystem and S3 regression case DAV 28 verifies expansion and calendar-query agreement, including exclusion of the erroneous March 1 dates and the 2036 post-COUNT occurrence.

Invalid recurrence dates are skipped without consuming COUNT under [RFC 5545 §3.3.10](https://www.rfc-editor.org/rfc/rfc5545.html#section-3.3.10). The native behavior matches the bare-February-29 rollover described by the primary [ical.js upstream fix c639be6](https://github.com/kewisch/ical.js/commit/c639be67b2f2616178c818322eb2666af789a682). This is a comparison with a documented upstream case, not proof of the exact parser revision bundled in the installed Thunderbird build or a claim that an available release includes that fix.

## Verified explicit-rule workaround

A separate otherwise equivalent resource used `RRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29;COUNT=3`. Thunderbird’s All Events rows were correctly February 29 in 2024/2028/2032. Its day views displayed 2028 and 2032, omitted 2036, and did not display this explicit series on March 1, 2025. Apple Calendar displayed both versions at 14:30–15:30 Asia/Kolkata in 2028/2032, with neither in 2036. Independent expansion returned the same intended dates for both forms, and both original resource hashes were preserved.

For this tested timed leap-day series, specifying the month and day explicitly is a client-compatible authoring option. Do not silently rewrite existing stored rules or generalize this evidence to every recurrence shape. No application bundle, profile parser or system setting was patched. Upstream client-update verification remains follow-up work.

Private evidence is retained in `compatibility-followup/recurrence-native-proof.json`, `dav-manifest.json` and the complete DAV suite logs. Other native monthly day-31 and last-weekday cases passed in both clients; see the [follow-up qualification record](client-compatibility-followup.md).
