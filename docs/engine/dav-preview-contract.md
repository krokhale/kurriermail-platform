# Hosted Contacts/Calendar preview contract

Agreed engine/application direction,18December2026. The first implemented slice is verified by [thirty-case HTTP/TLS evidence](evidence-dav-preview-2026-12-18.json). Canonical resources are RFC vCard/iCalendar blobs in the same engine store with PostgreSQL collection/object/change metadata. No parallel JSON content store; derived summaries are rebuildable caches. Imported SQLite DAV behavior remains reference until native adapters are ported.

## Access and discovery

Delegated bearer uses the existing data audience/purpose and CURRENT active tenant/principal/membership. Management keys cannot access object data. Collections are workspace-owned, with explicit principal Read/Modify grants independent of mail accounts. Modify requires Read. Explicit delegated collection creation grants creator Read+Modify as that operation's deliberate behavior. No automatic creation on sign-in, no workspace-admin/mail-account implied access. Creator is provenance, not a grant-administration bypass; product-authorized management operations assign grants. Removing a member clears DAV grants and device credentials with the same atomic lifecycle as mail. Tenant suspension preserves assignments.

GET `/dav/v1/session` returns `{ capabilities: { contacts, calendar, changes, recurrenceQuery, events:false, scheduling:false, nativeDav:false }, collectionsUrl }`. No JMAP Calendar/Contacts or native CalDAV/CardDAV capability is inferred. Mail SSE covers only Email/Mailbox; DAV is revalidated after mutations and reconciled through its own collection changes, initially without live events.

## Collections and grants

- GET `/dav/v1/collections?kind=calendar|addressbook&limit=50&cursor=...` -> `{list,nextCursor}`; current visible grants only. Default50/max100, UUID keyset cursor.
- PUT `/dav/v1/collections/{id}` + `If-None-Match: *`, JSON `{kind:"calendar"|"addressbook",name,timeZone?}` ->201 `{collection}`. Caller SDK supplies stable UUID. Calendar timeZone is an explicit IANA name, defaultUTC; address books omit it. Creation is explicit and does not freeze provisioning defaults.
- GET `/dav/v1/collections/{id}` -> `{collection}`.
- PATCH `/dav/v1/collections/{id}` + exact `If-Match`, JSON `{name}` -> `{collection}`. Initial calendar timezone is fixed after creation to avoid silently reinterpreting floating resources.
- Management GET `/v1/tenants/{tenantId}/collections` and GET `/v1/tenants/{tenantId}/collections/{collectionId}/grants` expose metadata only, existing `{list,nextCursor}` envelope.
- Management PUT `/v1/tenants/{tenantId}/collections/{collectionId}/grants/{principalId}` JSON `{read,modify}`, Idempotency-Key -> existing `{operationId,resource}` transaction/replay contract. Grants require same-tenant membership. Empty rights revoke.

Collection fields: `id,kind,name,timeZone,state,etag,myRights:{read,modify}`. Metadata management omits resource content. Grant administration is not part of Modify.

## Objects

- GET `/dav/v1/collections/{id}/objects?limit=50&cursor=...` -> `{collectionId,state,list,nextCursor}`.
- Calendar list additionally requires paired RFC3339 UTC `start`/`end` to expand a window (maximum366days). Without a window, return master summaries. Window results contain `occurrences`; maximum2,000 across a page; excessive work returns an explicit error, not silently incomplete success.
- GET `/dav/v1/collections/{id}/objects/{objectId}` -> `{object}` including exact `data` RFC text and derived contact/event summary.
- PUT `/dav/v1/collections/{id}/objects/{objectId}` + `If-None-Match:*` for create or exact `If-Match` for raw replacement. Body is exactly one of `{data:string}`, `{contact:...}`, `{event:...}`. Typed create uses objectUUID as stable UID; raw import retains its UID. UID cannot be rebound on update.
- PATCH same object URL + exact `If-Match`, body `{contact:partialFields}` or `{event:partialFields}`. Omitted fields remain unchanged; unknown RFC properties/components are preserved when serializing the changed resource. Complex unsupported edits reject instead of flattening. No raw-data patch.
- DELETE same object URL + exact `If-Match` -> `{deleted:true,id,state}`. Deletes produce durable tombstones. No destructive collection-delete endpoint in this first slice.
- GET `/dav/v1/collections/{id}/changes?sinceState=opaque&limit=100` -> `{collectionId,oldState,newState,hasMoreChanges,changed:[{id,etag}],deleted:[id]}`. Default100/max1000; state is collection-bound durable commit order, unrelated to mail cursors. No history pruning initially.

Object fields: `id,name,uid,etag,kind,editable,contact? | event?,occurrences?`; detail GET also includes exact raw `data`. Stable resource name is stored separately from embedded UID; future native DAV uses the same resource metadata/blob. ETags are strong opaque quoted values. Missing/mismatched conditions return412 `preconditionFailed`; foreign/missing resources404 `notFound`; insufficient write rights403 `forbidden`; unsupported complex typed edit409 `unsupportedEdit`; malformed text/timezone/date/field400 `invalidData` or `invalidRequest`. JSON body limit1MiB. Every mutation rechecks access/conditions after object work and commits object/change/audit together. Failed writes leave prior bytes/state intact. No automatic uncertain mutation replay.

## Contact fields

Typed fields: `fullName` (required on create), optional `givenName,familyName,emails:[{value,label?}],phones:[{value,label?}],note,birthday`. Labels initially home/work/other/mobile; basic TYPE preservation applies to unchanged fields. Birthday is `YYYY-MM-DD`, `--MM-DD` or null. Engine creates vCard4.0 and validates/stores raw vCard3/4 imports with existing validators. Patch updates only supplied properties and preserves others. Groups/photos/custom date editing are not first-slice UI features; raw resources remain retained/exportable and unsupported structured edits can be read-only. Inputs use normal text, not pre-escaped RFC lines.

## Calendar fields

Typed fields: `title` (required on create), `description,location,allDay,start,end,timeZone,recurrenceRule`.

- allDay true: start/end are `YYYY-MM-DD`; end is EXCLUSIVE. No UTC timestamp substitution for DATE values.
- allDay false: start/end are local ISO `YYYY-MM-DDTHH:mm[:ss]` and an explicit IANA timeZone (orUTC); end must follow start. Nonexistent or ambiguous local values reject rather than guessing. Language does not choose timezone.
- recurrenceRule is null or the RFC RRULE value (without `RRULE:`), validated by existing recurrence logic. The first editor changes the complete simple series, not a detached occurrence. EXDATE/RDATE/EXRULE, multiple VEVENT overrides, custom timezone definitions or other unsupported complex edits are read-only for typed editing; exact raw replacement remains conditional and validated.
- Window expansion reuses the existing bounded recurrence evaluator, including all-day boundaries, DST, COUNT/UNTIL and native exception resources. Occurrence fields: `start,end` as UTC RFC3339, `allDay`, `dateStart,dateEnd` for DATE events, `recurrenceId`, `title,description,location`; parent object ID/etag remain stable.

Read-only raw event summaries may have `end:null` when the RFC resource has no
explicit DTEND (for example, a DURATION property). Typed create/edit requires an
explicit end. Raw query expansion still uses the RFC duration rules. Do not reject
an entire collection because a read-only resource lacks an editor field.

Unchanged imported properties retain their values and parameters. Typed edits
serialize normalized RFC property names and folding; detail GET returns exact
stored bytes. Grouped Apple phone/email/date replacements reject unsupportedEdit
when replacing the field would leave companion labels stale. vCard3 birthdays
retain full-date/Apple omitted-year syntax; new vCard4 uses basic/reduced dates.
The mobile phone label maps to RFC TYPE=cell and back; vCard4 plain phone values
declare VALUE=text.
Read projections retain arbitrary existing TYPE labels (for example voice,
internet or a custom label). The home/work/other/mobile list restricts typed
replacements, not imported data or reads. Editors must send only changed fields
and preserve unknown labels/parameters on untouched fields.

Four DAV requests and four parser/object jobs are admitted concurrently (shared
transfer/object gates with mail); excess transfers return429 rateLimited. RFC
work runs outside the async executor. A window page scans at most100 resources
and returns at most2,000 occurrences; empty matching pages can still have a
nextCursor. JSON input is limited to1MiB and each derived summary to32KiB. Orphan
immutable blobs after a rejected/rolled-back write are not visible resources;
garbage collection is a separate pending maintenance concern.

No invitations, attendee/RSVP delivery, scheduling inbox/outbox, tasks or external mail send. Parser/recurrence correctness, collection isolation, ETags, stale/conflict writes, exact raw preservation, all-day/DST/recurrence and revocation receive actual PostgreSQL/HTTP/TLS evidence before capability claims.
