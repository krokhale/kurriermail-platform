# Bound mail Get results

This SDK slice follows the [frozen Get contract](https://github.com/krokhale/kurriermail-platform/blob/23c3df9fb80031fdfde96aa5a8dc9df4682e69ba/docs/engine/get-read-contract-proposal.md),
recorded [before implementation](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7863754961).
Owning fixtures/types, assigned independent review and actual SDK/S3 qualification
pass against engine bd4a840. The [source-attributed evidence](evidence/mail-read-integration.json)
records the separate engine checks and record-preserving upgrade.

The existing public signatures and DTO projections are retained:

- `getMailboxes` accepts explicit IDs or its existing default null/all.
- `getThreads`, `getMessageSummaries` and `getMessages` require explicit arrays.
- `getMessageStructure` selects one Email and returns its found-or-missing envelope.
- `getIdentities` and `getSubmissions` retain their existing explicit/null forms,
  full envelopes and convenience wrappers.

These typed inputs use canonical lowercase hyphenated UUIDs for accounts and
targets. Uppercase, compact and other protocol Id spellings are rejected before
transport; they are not silently normalized. Use `mail.call` for the raw protocol
Id contract. An explicit array accepts at most100 entries **before** first-order
deduplication. One hundred repeated entries are valid;101 are not. Input arrays
are never mutated. Empty arrays still perform the read to obtain current state
and enforce current access.

Every result binds to the requested account. Found IDs and notFound must be
unique, disjoint and complete for the selected explicit IDs. Foreign, duplicate,
overlapping or omitted outcomes fail with invalidResponse. Shuffled valid results
are accepted without reordering. Existing null/all forms require unique bounded
lists with empty notFound. The concrete guard is shared with Identity/Submission
reads; it is not a second request transport or feature registry.

Metadata summaries keep their explicit properties and request no MIME. Full Email
and structure reads retain their existing body options/projections and work limits;
no body fields are invented for partial projections. The typed full-read option
maxBodyValueBytes keeps its existing0..65536 subset, while the raw engine accepts
the frozen full UnsignedInt range. For that raw Get field, decimal/exponent forms
use the existing parsed Number value and normalize once; discarded decoder precision
near2^53 remains an explicit preview limit. No global parser or write-digest change
is included. No typed null/all Email or Thread method is
added. Existing explicit-ID helpers do not require the new engine getAll flag.

Method failures returned inside HTTP200 are still failures. requestTooLarge is
preserved as a finite non-retryable error, independently of the existing tooLarge
MIME-work error. tooManyIdentities and legacy tooManyObjects remain safe codes.
The engine's existing total-authorized Identity cap is an explicit preview
exception, including on subset reads; this SDK does not redesign that policy.
Private diagnostic descriptions are not returned. Neither malformed success nor
method failure causes an automatic retry, splitting or state refresh.

The initial owning checks pass86 SDK tests, SDK/web types and scoped formatting/
whitespace. Existing mail-filter non-null assertion warnings are unchanged. Tests
exercise frozen inputs, shuffled valid outcomes, missing/foreign/duplicate/overlap
failures, canonical UUID/count preflight,100/101 repeated IDs, empty state reads,
bounded null/all mailboxes, complete single-message structures and finite errors.
The seven-call mailbox page, query history, schema/provider behavior and broader
transport limits are not redesigned by these binding guards.

Actual SDK/S3 qualification passed in6.275457125s using a fresh synthetic tenant.
A separate read-only check preserved all seven earlier SES statuses, thread IDs
and canonical hashes. No new submissions, sends, production resources, UI changes,
reconstruction or new storage were selected.

`pnpm test:mail-reads` is the committed API-only journey. It requires the matching
getAll capability before uploading mail, uses existing writes only to prepare
three synthetic messages and a101-folder count boundary, then checks explicit,
empty, missing/foreign and raw null/all reads. It compares message/part hashes and
Email/Thread/Mailbox views, exercises finite count errors and current read-only/
revoked grants, and finally disables only its new tenant. The source/types are
checked and the unchanged journey passed after the independently reviewed engine
handoff. It disabled only its own tenant in the final cleanup. The SDK remains a
typed product contract over the same engine/JMAP kernel; this read boundary does
not complete standard Mail, external-client authentication or native PG protocols.
