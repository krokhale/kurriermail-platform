# Local reply context SDK

This SDK slice targets the [agreed canonical-header cache contract](https://github.com/krokhale/kurriermail-platform/blob/1c70c04e28a5964a4ee6d85dff11ca69f03661d2/docs/engine/canonical-header-cache-contract-draft.md),
recorded [before implementation](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7862454219).
The engine implementation and actual SDK/S3 qualification are separate pending
gates; mock tests do not establish a live capability or completed reconstruction.
The initial prepare phase has now passed on the unchanged schema8 fixture in
18.14s; mixed, operator reconstruction and final verify remain pending. See the
[phase-attributed evidence](evidence/canonical-cache-integration.json).

`PreparedReply.replyContext` maps the engine's `kurrierReplyContext` property to
the public SDK name. With `preview.features.replyParentContext` enabled it is
either `{parentEmailId}` or null. Older engines omit it and retain the existing
prepared-reply result shape. Nonnull context must bind to the requested parent;
internal thread/hash facts are not part of the public context.

`DraftInput.replyContext` is optional. An object or explicit null maps exactly to
`Email/set.create[creationId].kurrierReplyContext`, including the original intent
digest. Omission preserves existing creation/inheritance behavior; null explicitly
clears context on the new draft. Both explicit forms require the advertised feature
and preview capability, including when standard Mail is also available. There is
no automatic retry or regeneration from current parent data.

`mail.getDraftReplyContext` requests only id and the vendor property through
Email/get. It returns an account/state/list/notFound envelope with a public
`replyContext` field, bound to one requested Email ID. It invents no body fields or
full Email object and does not request MIME. A null context is distinct from a
missing Email. A null reload value can mean there is no currently usable explicit
parent; ordinary replacement callers should omit the input to inherit server
provenance unless they intend to clear it.

The engine remains responsible for current account grants, canonical-parent
version, exact ancestry and immutable source association. Legacy0/1 parents yield
null during preparation; fresh explicit context for them is invalidReplyContext
until reconstructed. Canonical2 parents support the local bridge, including a
parent without a supported Message-ID. No parent header is invented. Different
subjects fork normally while retaining valid context provenance; clearing context
does not force a fork when ordinary headers group naturally.

This bridge preserves local conversation continuity when canonical NFC/last-header
read fields differ from frozen operational grouping facts. Historical and future
remote receivers can still use differing v1 namespaces; no remote normalization
bridge, fabricated provider alias or old-thread regroup is claimed. UI transport
wiring and visual work are deferred in this initial SDK slice.

Owning checks cover old omission, advertised null/object responses, strict parent
binding, internal-field rejection, immutable request presence/null semantics,
metadata-only reload, feature negotiation beside standard Mail and finite errors.
Actual phased qualification will first freeze new synthetic legacy rows on schema8,
then exercise mixed versions after a reviewed schema9 upgrade, then verify only
the explicitly selected reconstruction scopes. It creates no submissions and
preserves all seven previous SES proofs with a separate read-only check.

The committed API-only qualifier is `apps/web/tests/canonical-cache.test.ts`, run
with `test:canonical-cache`. Set `KURRIER_CANONICAL_TEST_PHASE` to prepare, mixed or
verify and `KURRIER_CANONICAL_TEST_RECEIPT_FILE` to an absolute path in a private
owner-only directory. Receipt/scope files are created with exclusive mode600 writes;
each phase refuses its existing reservation before any API mutation. It never
starts/migrates an engine or applies a cache policy.

Prepare must run against the old schema8 fixture. It creates one synthetic tenant,
two principals with explicit grants, eleven source messages and two metadata-only
copies. It captures canonical header oracles separately from legacy convenience
values, stable IDs/bytes/parts/bodies, and frozen successful draft/copy intents.
Malformed quoted-printable retains raw/header recovery and an explicit body error.
The equal-view cohort must already match all eleven fields, testing a later stamp
without a false Email change.

After the independently reviewed schema9 upgrade, mixed verifies honest legacy
Get versus canonical Parse, legacy-context refusal and exact prior-intent replay.
It creates a legacy-copy1 and new canonical2 imports/drafts/copy, including a
parent without Message-ID. It then freezes the mixed views and expected eligible
counts: eleven source and three target rows. **No apply occurs at upgrade or in
this test.** Only after mixed passes may the engine operator reconstruct these
two explicit scope files and save each finite CLI result into private
`.source.apply.json` / `.target.apply.json` arrays.

Verify checks the selected receipts, all eleven convenience oracles, full/parse
agreement, immutable bytes/parts/body fields, unchanged Mailbox/Thread state and
exact Email-only repair deltas. Known leap/offset dates have an explicit expected
sort order. It exercises local context, subject fork/return, copied-context
clearing, first frozen draft Message-ID retention and current grant denial, then
disables only the new tenant. Actual executions and remaining gates belong in the
PR report; the source and type checks alone do not claim these phases passed.
