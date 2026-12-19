# Kurrier business context and standalone DAV direction

Maintainer direction recorded 18 December 2026. This records requirements/design context; the standalone implementation is now described in the [DAV support matrix](dav.md). It is not a frozen SDK/schema. It supersedes the earlier plan that CalDAV/CardDAV would remain exclusively in Kurrier. The engine now implements local IMAP, capture-only SMTP and standalone HTTPS DAV with explicit collection grants. Kurrier integration remains deferred.

## Business context supplied by the maintainer

Kurrier has workspaces whose owner can assign or unassign email identities to members. Assuming the workspace has the required paid entitlement, a member sees and can use the identities assigned to them, including through external mail clients. Today the maintainer also provisions Baikal accounts with separate DAV credentials.

An email identity can be shared by several members of a workspace. These users access the same underlying mailbox. When one member leaves or loses an assignment, their access must end while the mailbox and the other members' access remain intact.

The desired direction is to stop operating a separate Baikal account/credential lifecycle for each user alongside IMAP/SMTP credentials. The engine should eventually provide IMAP, SMTP submission, CalDAV and CardDAV with a coherent identity, credential and resource-grant model. Kurrier will later provision and revoke access through a narrow integration/SDK.

These are maintainer-supplied business requirements; this note is not a fresh audit of Kurrier's current DAV implementation or its in-progress branches.

## Identity and access requirements to preserve

| Concept | Responsibility |
| --- | --- |
| User/principal | The person or service authenticating. An email identity is not a substitute for this subject. |
| Credential | Belongs to a principal, optionally a device/client, with explicit service/resource scope. It must be independently revocable. |
| Workspace/tenant boundary | Scopes resources and membership. Leaving one workspace must not invalidate legitimate access to another workspace. |
| Resource | A mailbox/email identity, calendar or address book. Resource existence and ownership outlive an individual member's grant. |
| Grant | Authorizes a principal to use a resource with defined rights. Several principals can have grants to the same resource. |
| Kurrier entitlement policy | Kurrier decides paid membership, assignments and commercial policy. The engine enforces the resulting scoped access; it does not implement Kurrier billing. |

Design toward one credential lifecycle across enabled IMAP/SMTP/DAV services, rather than requiring separate Baikal passwords. A user/device credential may authenticate to multiple services if its scope allows it; authentication alone does not grant access to every resource. Never replace individual credentials with a shared public mailbox password.

Revoking a credential, membership or resource assignment must remove the affected access across the applicable protocols, including established sessions and cached authorization. Removing one mailbox assignment must not delete the mailbox or rotate other members' credentials. Leaving a workspace must preserve resources and the remaining members' grants. Removing one credential must not automatically destroy the principal or every other device credential.

Shared email access does not automatically grant access to another person's calendars or contacts. Personal and shared DAV collections require their own grants. Use synthetic multiple-principal/shared-resource cases from the beginning, even before Kurrier integration. The existing one-owner prototype is not sufficient evidence for this model.

## Apple client experience

Product aim: users can set up their email identity with minimal configuration and use Mail, Calendar and Contacts with the same appropriately scoped credentials. The maintainer would like Calendar and Contacts switches alongside Mail/Notes in Apple's account setup.

Treat the exact account-registration UI as a separate interoperability acceptance goal, not a consequence guaranteed by implementing DAV. Apple documents an Other CalDAV Account path (including automatic email/password discovery), a separate Other Contacts Account path, and account-type-dependent service switches. Generic IMAP setup must not be assumed to acquire Calendar/Contacts switches solely because DAV endpoints exist.

Implement standard DAV discovery, then test the supported macOS and iOS setup paths. Evaluate whether automatic discovery or a configuration profile can reduce entry steps. A profile may bundle service configuration; that is not proof Apple will merge the services into one provider-style account panel. Record the actual observed flow and any platform constraints. This concerns Internet Accounts/client setup, not the user's Apple Account identity. Notes behavior remains separate; do not promise a new Notes service through DAV.

## Accepted delivery order

Maintainer clarification, 18 December 2026: start with separate native Apple Calendar (CalDAV) and Apple Contacts (CardDAV) account setup. Working standards-based CalDAV and CardDAV support is the first deliverable; a combined mail-led account setup must not block it.

Use the coherent user/credential/grant model across services from the start, even when Apple displays separate account entries. Include the standard DAV discovery needed by those clients in the initial protocol work. Combined Mail/Calendar/Contacts registration or profile-assisted setup is a later client-onboarding improvement, subject to observed platform support; it does not replace either protocol implementation.

## Standalone server approach before integration

Build CalDAV and CardDAV in this independent Rust engine, using RFCs as the normative protocol references and suitable OSS protocol/format libraries where they fit. Record exact library versions, supported features, maintenance and licensing; reference-server behavior is interoperability evidence, not a substitute for the standards or permission to copy implementation code.

A proposed implementation sequence, following the accepted delivery order:

1. Assess the RFC baseline, separate Apple Calendar/Contacts setup and Rust WebDAV/XML/iCalendar/vCard library options. Publish a support matrix and settle the identity/grant boundaries before dependent code.
2. Build a local verified-HTTPS WebDAV/DAV foundation with generic principals, explicit collection grants, discovery, durable resources, stable URLs and ETags/conditional writes. Use standalone synthetic provisioning, not Kurrier's database or live Baikal accounts.
3. Add CalDAV and CardDAV vertical slices: create/read/edit/delete, calendar/address-book queries and multi-get, restart persistence and synchronization/deletions. Calendar compatibility must include recurring events, exceptions and time zones; contacts must preserve supported vCard versions, photos, groups and unknown properties deliberately.
4. Test Apple Calendar and Contacts plus independent protocol clients, concurrent edits/conflicts, offline changes, restart/recovery, multi-principal access, revocation and isolation. Extend backup/restore to the new collections and durable change/tombstone state.
5. Demonstrate separate Apple Calendar/Contacts setup and daily editing/sync workflows, documenting supported scheduling/sharing extensions and genuine limits. Calendar storage/sync is not automatically complete meeting scheduling; invitations, scheduling inbox/outbox and notification delivery need explicit later scope.

Only after standalone DAV is working should we design and implement the Kurrier SDK/adapters, SES integration and a verified migration away from existing services. Keep an independent service boundary: no imports of Kurrier business tables, membership logic or billing code into the engine.

## Accepted capability decision and remaining provisioning policy

The maintainer approved building both private and explicitly shared calendars/address books now, with generic read/write grants. The standalone implementation supports both; automatic Kurrier defaults remain open. Personal calendars or contact books are not automatically shared because an email identity is shared.

Current native recurrence qualification and remaining daily-use limitations are tracked in [the compatibility record](dav-compatibility.md). This does not choose Kurrier provisioning defaults or authorize SES integration.

## Decisions still to settle for integration

- Which personal/shared collections Kurrier provisions by default, whether shared resources are associated with an email identity or workspace, and resource ownership policy after a member leaves. Generic private/shared collections and read/write grants are already supported.
- Client login/account layout for a person assigned several email identities. A consistent credential lifecycle does not automatically decide whether clients see one namespace or several account registrations.
- Shared versus per-user mailbox read/flag state, and which DAV sharing/scheduling behavior the first release promises.
- Exact revocation/session semantics, sync-token retention/full-resync behavior, supported vCard/iCalendar features and the observed Apple setup route.

These are open design choices, not reasons to block recording the business context now. The new direction does not authorize deleting or migrating Baikal, changing existing Kurrier DAV branches, production data use, live invitations/email, DNS/provider changes, merge or deployment.

## Primary references

- [CalDAV — RFC 4791](https://www.rfc-editor.org/rfc/rfc4791.html)
- [CardDAV — RFC 6352](https://www.rfc-editor.org/rfc/rfc6352.html)
- [DAV service discovery — RFC 6764](https://www.rfc-editor.org/rfc/rfc6764.html)
- [WebDAV collection synchronization — RFC 6578](https://www.rfc-editor.org/rfc/rfc6578.html)
- [Apple Calendar account setup](https://support.apple.com/guide/calendar/add-calendars-and-calendar-accounts-icl4308d6701/mac)
- [Apple Contacts account setup](https://support.apple.com/guide/contacts/add-contacts-from-icloud-google-and-more-adrb7e5aaa2a/mac)
- [Apple Internet Accounts settings](https://support.apple.com/en-euro/guide/mac-help/mh35705/27/mac/27)
- [Apple configuration-profile payloads](https://developer.apple.com/documentation/devicemanagement/profile-specific-payload-keys)
