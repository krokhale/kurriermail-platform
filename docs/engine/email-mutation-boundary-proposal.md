# Existing Email update/destroy boundary contract

Status: **agreed and frozen before runtime edits**. The engine and SDK owners
accepted this selected contract under standing maintainer authorization. The
historical proposal filename preserves links; implementation and live development
qualification remain separate work with independent exact-source review.
Base main: `3f140eda865c6f4faee98691555d99fb9a4a1548`. The query pair is merged;
development continues on its reviewed ff4 runtime. No shared-service operation,
migration, object-store access or existing-account mutation belongs to this design.

## Selected operation and evidence

Complete the existing Email/set **update/destroy** argument, item-error and result
boundary before undertaking standard MIME creation. References:
[RFC8620 §5.3](https://www.rfc-editor.org/rfc/rfc8620.html#section-5.3),
[RFC8621 §4.6](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.6).
This is a staged preview, not complete standard Email/set or Mail conformance.

`email_set` currently routes any nonempty object `create` to vendor `DraftSet`.
That path requires its existing mutation UUID and has its own strict fields,
replacement/context semantics, source work and immutable replay digest. The
remaining route shares `SetArgs` and `object_error` with Mailbox/set. Its
`patch_email` also serves submission on-success patches; `destroy_email` serves
copy cleanup and draft replacement. These consumers prohibit a global decoder,
shared error-policy or helper-semantic replacement in this slice.

A pinned existing-binary probe in a fresh disposable UUID database passes in
1.308 s. It inventories null operation maps and 101 operations returning
invalidArguments; account/target UUID aliases accepted; overlap rejecting the
whole method; bad pointer escape returning invalidProperties; unknown destination
returning notFound; keywords:null rejected; duplicate destroy returning the same
ID in destroyed and notDestroyed; and the raw unescaped slash suffix succeeding.
[Design evidence](evidence-email-mutation-design-2026-12-19.json) records exact
inputs/log hashes without source payloads or machine paths. No candidate code was
needed, and the shared development fixture was untouched.

## Routing and request arguments

Keep the existing nonempty-object-create dispatch **before** the new noncreate
decoder. Its generic creation-reference resolution, vendor request bytes/digest,
replay-before-validation, completed/pending receipts and capability negotiation
remain unchanged. Mixed nonempty create with update/destroy remains rejected by
the existing vendor contract; do not reinterpret it as general MIME creation.

For the noncreate route, allow exactly accountId, ifInState, create, update and
destroy. create may be absent, null or an empty object only. Wrong containers and
unknown arguments are invalidArguments. update may be absent/null/object; its
values remain arbitrary JSON for per-item patch validation. destroy may be
absent/null/array of strings. Empty operations are a legitimate authorized no-op.

Validate the full envelope, record-key syntax and destroy members before count:
well-typed syntactically valid input with update-key count plus destroy-array
length above 100 returns requestTooLarge **before deduplication/resolution**.
No numeric field or global JSON decoder is added. Existing HTTP/request/Core
limits are not redesigned or claimed to become fully reconciled here.

accountId is a protocol Id; native canonical lowercase UUID account lookup follows
the current Read/Modify model. A syntax-valid noncanonical/unknown account returns
accountNotFound, not a normalized writable account. This intentionally tightens
the observed account-alias acceptance only on this selected route.

ifInState absent/null means no guard. Otherwise require a String of at most 2048
UTF-8 bytes; an empty/unknown/stale string means stateMismatch after current Modify.
Use the existing shared write-state decoder, including already-issued historical
aliases; do not alter shared readers, producers, SSE, intent digests or journals.
Return canonical known oldState/newState; never promise oldState equals the exact
guard spelling. All-failed and successful no-op calls retain state.

## IDs, creation references and collision policy

The selected explicit validity amendment: existing record targets
use canonical native UUID lookup. A syntax-valid compact/uppercase/unknown target
returns per-item notFound after current Modify; never mutate through an alias.
The probe documents that this tightens previous raw write alias acceptance. The
typed SDK already selects canonical UUID inputs. Destination UUID value decoding
in raw mailbox maps/paths retains its existing helper policy; this is not a
global UUID or shared mutation-helper change.

Recognize `#creationId` target references whose suffix is a protocol Id before
resolution as well as ordinary protocol IDs (1..255 ASCII alphanumeric, hyphen or
underscore bytes). Unresolved target references return per-item notFound;
unresolved destination references return invalidProperties/mailboxIds. Never
resolve keyword names, user text or other arbitrary values.

For **noncreate Email/set only**, defer the generic creation resolver to an owning
route that receives a read-only map of prior createdIds, following the existing
import ownership pattern. Direct kernel email_set callers use an empty map through
the same route. Vendor creates and Mailbox/Copy/Submission resolution are unchanged.
Current Modify and state guard precede any source-dependent item work.

The selected collision distinction:

- Two update target keys resolving to the same ID are a structural map collision:
  invalidArguments for the method, detected before any mutation. Preserve this
  existing whole-method exception; do not promise valid neighbors survive it.
- Duplicate resolved destroy IDs are processed once, in first-request order.
  Their original entries still count toward 100. No ID appears in both destroyed
  and notDestroyed merely because it was repeated.
- An ID in resolved update and destroy returns notUpdated:willDestroy, while its
  destroy is independently attempted. Missing destroy can still be notFound.
  This replaces the current whole-method overlap rejection deliberately.
- Destination-reference collisions inside one patch are local: whole mailbox-map
  collisions are invalidProperties/mailboxIds; duplicate resolved child paths are
  invalidPatch. Unrelated valid items survive. No silent overwrite.

This target-collision exception and canonical-target amendment are agreed design
choices, not claims that the prior resolver already has these semantics.

## Writable patch subset and errors

Retain only keywords and mailboxIds whole maps or their existing child paths.
Do not add arbitrary nested JSON, writable headers/body/Date, read-only whole-object
round trips or MIME creation. Keep the raw historical unescaped-slash suffix
behavior: `keywords/a/b` addresses keyword data `a/b`. Existing tilde decoding and
raw destination UUID parsing remain; typed callers continue their strict escaped
two-component subset. Do not silently repair this raw compatibility quirk.

Classify per item before side effects:

- A nonobject PatchObject, malformed tilde escape or supported root/child overlap
  is invalidPatch. Paths inside arrays/unsupported recursive pointer structure are
  not enabled by this preview. Raw slash-as-key compatibility remains the explicit
  exception rather than a new recursive path evaluator.
- Unsupported writable/read-only fields and wrong property values are
  invalidProperties. Optional properties contains only the finite known root names
  keywords/mailboxIds when applicable; never expose descriptions, unknown fields,
  source content or untrusted path diagnostics.
- `keywords:null` deliberately resets to its default empty map on this route.
  Whole keyword maps remain true-only, at most 64 existing IMAP Atom keys, each
  1..128 bytes. Child true adds and null removes; removing an absent key is a no-op.
- mailboxIds:null/empty, false entries, more than 100 resulting folders, unresolved
  or unknown/foreign folders are invalidProperties/mailboxIds. Existing true/null
  child add/remove semantics remain; the final set must be nonempty and same-account.
- Unknown/deleted Email targets are notFound. After current Modify/guard and any
  structural target-collision check, establish target existence before classifying
  its patch or destinations. Invalid patch data must not hide target absence by
  mutating another record or looking up foreign data.

The implementation must reuse existing keyword/folder/patch operations rather than
copying a second mutation algorithm. Route-local normalization/classification may
adapt the inputs/errors; shared submission patches retain their prior behavior.
Any necessary helper factoring must preserve the old shared wrapper and prove
submission/copy/draft callers unchanged, rather than extending their contract.

## Transaction, grants and results

Keep one account transaction/current Modify lock and the established guard. No
Send-as credential is needed or copied. No object loading/decoding/fetch or raw
payload change is required, including for malformed-MIME Emails.

Each expected per-item update/destroy outcome is atomic. Use the established
savepoint pattern where necessary so a rejected item leaves no memberships, UID
frontier, flags, journal, audit or partial Email/Thread/Mailbox changes. Continue
valid neighbors. Unexpected database/integrity/audit failures are sanitized
serverFail and roll back the entire method, including prior successes; never catch
an aborted PostgreSQL transaction as a successful partial result. No new job,
history table, replay UUID, automatic retry or uncertain-success reclassification.

Retain existing immutable IDs/source association/raw bytes. Successful no-op patch
is updated with null but generates no false journal/audit. Real keyword/membership
changes and deletion retain existing atomic Email/Thread/Mailbox journal/count
effects. Copies, cleanup receipts, accepted provider jobs and draft replacements
keep their own unchanged semantics.

Response has accountId, oldState, newState and all six outcome fields. With no
creation on this route, created/notCreated are null. Empty updated/notUpdated/
destroyed/notDestroyed are null, rather than the current empty containers. Successful
updated values stay null. Every distinct resolved requested ID has exactly one
outcome **within its own update or destroy operation**; willDestroy permits the
same ID in notUpdated and destroyed/notDestroyed. No false cross-operation
disjointness rule. Native resolved-key behavior remains for successful references;
unresolved references retain their original key in the failure map.

## Matching SDK appendix

Keep setMessages/updateMessage names and signatures; no deleteMessage API exists
or is selected. setMessages keeps its required frozen guard, at most 100 combined
operations, canonical input subset, no duplicate destroy/update-destroy overlap,
strict escaped pointer subset and complete per-operation result binding. It need
not expose every newly allowed raw null/overlap/reference form.

Compose createMessageMutationClient inside existing createMailClient, as the
Query/Changes/Import owners already are; remove duplicate index composition. Move
updateMessage onto the same owner/concrete set binder while preserving its
per-item-error-to-throw behavior and return shape. Remove its duplicate broad
setResult/itemError binder when unused. No new transport/registry/DTO ownership.

Use existing canonicalUuid and opaqueState primitives locally: nonempty well-formed
UTF-8 states at most 2048 bytes, preserving aliases as opaque input. Do not compare
oldState to the guard or require newState advancement for a successful no-op.
Retain finite errors and null/empty result compatibility for older native engines,
including nullable oldState. SDK optional properties is a unique array of at most
two known roots, keywords/mailboxIds, not arbitrary error payloads.

Preflight the existing combined operation/root-map counts before nested Zod
parsing/cloning, retaining current limits rather than inventing a global parser or
new native patch limit. Canonical destination folder IDs are a stricter typed patch
subset only. Shared messageMailboxes/keywords exports used by import stay behavior
equivalent; do not silently tighten import or copy.

SDK before-evidence: its current character-count state schema accepts 2050 UTF-8
bytes (`é` repeated 1025), confirmed by a retained expected-rejection failure with
no live API call. Add the focused byte-boundary regression plus shared-owner and
complete nullable/partial/willDestroy error fixtures; no oldState echo invariant.

## Acceptance and limits

The canonical-target amendment, target-collision method exception and SDK null/
subset choices above are jointly agreed. Record this exact frozen commit and the
selected implementation scope in issue #5 **before runtime edits**; no additional
human approval is needed for the agreed development work. Preserve the design
probe as historical evidence rather than claiming it tests the implementation.

Author checks: Rust/fmt/all-target denied Clippy; affected mutation/creation/
submission/copy/draft cases plus full hosted HTTP and verified TLS as justified.
New disposable cases cover absent/null/empty/invalid/count precedence, canonical
account/record/destination distinctions, references and collision neighbors,
duplicate destroy/overlap outcomes, malformed pointer versus property errors,
keyword default/no-op, all-failed states, current Read-only/revoked grants, exact
raw/MIME recovery, per-item rollback and fatal whole-batch rollback/UID/audit proof.

Independent engine/source acceptance precedes a coordinated owned development
restart with all 32 tables/247 columns/nine migration records/configuration/binding
preservation. Only then run the unchanged reviewed fresh-tenant SDK qualifier and
separate seven-provider-record zero-send verifier. No migration, maintenance,
existing-tenant grants, storage retarget, provider send, UI or production scope.
MIME creation, read-only property echo support, full standard Mail, external client
authentication and broader Submission/Identity mutations remain separate gates.
