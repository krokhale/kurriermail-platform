# Native client limitations

Keep reproduced client differences separate from passing server and native qualification. These records describe tested versions and paths; they do not establish universal behavior or an available fix in every newer build.

| Client / path | Record |
| --- | --- |
| Mail send recovery: Apple offline sends need manual draft recovery in the tested path; Apple failed Sent saves move to Recovered Messages; Thunderbird retains an older draft after Sent Retry; Outlook automatic accepted-send/Sent-failure recovery remains unresolved; explicit receipt-based operator repair is now qualified. | [Native send recovery](native-send-limitations.md) |
| Thunderbird sudden server outage while still online: local flag can revert; explicit Work Offline replay is the separately tested path. | [Unexpected-outage flags](thunderbird-offline-limitation.md) |
| Thunderbird bare yearly February 29 rule: March 1 rollover; explicit month/day selectors are the verified recurrence workaround. | [Leap-day recurrence](thunderbird-recurrence-limitation.md) |
| Thunderbird CardDAV: stale concurrent editor overwrites a peer note; limited custom-label/date display and no native server-group membership editor. | [Contacts conflict and editing](thunderbird-contacts-limitation.md) |
| Outlook for Mac: message/global outer body rendered without attachment controls; cause unclassified. | [Opaque attachment display](outlook-mime-limitation.md) |
| Apple Contacts custom-port account: failed saved sign-in refresh required the explicit scheme/host/port and existing credential; original queued uploads recovered. Fixed-credential queue replay passed after normal app restart; automatic retry was still pending at 134.735 seconds. | [Account recovery](apple-contacts-offline-recovery.md), [original observation](apple-contacts-reconnect-observation.md) |
| Apple Calendar: generated spring-forward nonexistent time is shifted and counted instead of skipped. | [Original DST qualification](dav-compatibility.md#known-apple-nonexistent-time-difference) |

Outlook’s generic CalDAV/CardDAV account support and unimplemented scheduling are protocol/client scope boundaries, not passing native features. Refer to the [ten-case matrix](multi-client-compatibility.md) for coverage and to the [native mail batch](native-mail-send-recovery.md) and [Contacts batch](apple-contacts-offline-recovery.md) for their separate evidence.

Current three-client uncertain-final-SMTP-reply qualification is still pending because native controls were unavailable for the [latest protocol/soak batch](uncertain-smtp-pilot.md). Keep this test-access gap distinct from the reproduced client behaviors above. Independent tests pass without establishing automatic native resend behavior.
