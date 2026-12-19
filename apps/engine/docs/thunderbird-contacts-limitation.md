# Thunderbird Contacts conflict and editing limitations

Observed on Thunderbird 162.0 with the existing synthetic CardDAV account over trusted HTTPS. These are separate from its [unexpected-outage flags](thunderbird-offline-limitation.md) and [bare yearly leap-day](thunderbird-recurrence-limitation.md) limitations.

## Concurrent edit can lose a peer change

Open the same original card in Thunderbird and Apple Contacts. Keep Thunderbird’s editor open with a phone change. Save a different note in Apple, and confirm that new canonical resource/ETag through GET. Save the stale Thunderbird editor. In the native reproduction, Thunderbird showed no conflict warning, its phone edit persisted, and Apple’s note was replaced by the original note.

Read-only inspection of the installed `modules/CardDAVDirectory.sys.mjs` found no `If-Match` use; its `_sendCardToServer` PUT details supplied no update precondition. The native observation matches [Mozilla bug 1996706](https://bugzilla.mozilla.org/show_bug.cgi?id=1996706), which documents missing CardDAV preconditions. The [primary provider source](https://searchfox.org/comm-central/source/mailnews/addrbook/modules/CardDAVDirectory.sys.mjs) also distinguishes this path from the Calendar provider. No particular fixed release is asserted, and the installed application was not patched.

The server correctly rejects stale conditional updates/deletes in independent DAV 02/11/29. An unconditional replacement cannot communicate the editor’s old ETag; changing server semantics or inferring a merge from its payload would not establish safe generic conflict resolution. Avoid overlapping edits to the same contact in this tested client build; close/refetch before another edit. That operational precaution is not a proven concurrent-edit workaround. Preserve the failed native receipt in readiness assessments.

## Custom labels, dates and server groups

Thunderbird displayed the grouped custom phone label as Work, and the seeded anniversary was not shown in the inspected card/editor. The label, anniversary, photo and unknown property survived its note write and Apple’s return write. That seeded field used the legacy X-ANNIVERSARY representation. The later [date/label batch](dav-offline-dates-labels.md) verifies that Thunderbird can natively add a standard ANNIVERSARY and edit a full leap-day birthday; both queued writes reached canonical storage. Its installed special-date editor recognizes ANNIVERSARY and BDAY. This does not qualify legacy extension display or arbitrary custom date/label editing.

The native CardDAV address-book menu disabled New List, and the installed provider returns false for mailing-list support. Apple-created server groups can appear as contact-like entries; this is not qualified Thunderbird membership editing. Local Thunderbird mailing lists and other add-ons are different paths and were not installed or certified here. The engine retains generic vCard group MEMBER data independently.

Native steps, immutable intermediate snapshots and installed-module hash are retained privately; the [batch record](native-conflicts-offline-contacts.md) distinguishes the successful Calendar conflict prompt and contact-preservation cases from these limits.
