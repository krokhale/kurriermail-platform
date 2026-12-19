# Exact copy timestamp input

`mail.copyMessages` keeps its signature, existing Zod preflight errors, caller UUID,
frozen guards and single transport. Its optional `receivedAt` now checks the
original fractional digits before a parser can discard precision. This follows
the [frozen Copy-only correction](https://github.com/krokhale/kurriermail-platform/blob/a8e9dd384e1a6a0db5084adfb12f81a49021513b/docs/engine/copy-date-precision-proposal.md),
[recorded before runtime edits](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7867544990).

The typed subset remains UTC ISO with uppercase `T` and `Z`. It now enforces the
existing native40-character limit and rejects leap seconds, written zero fractions
and any nonzero original digit after the sixth fractional digit. Whole seconds,
nonzero microseconds and additional exact zero tails within the length bound stay
valid. For example, `.1234560000Z` is retained verbatim; `.1234560001Z` fails before
transport. No JavaScript Date, floating-point conversion, rounding or string
rewriting determines precision. ISO input is ASCII, so its character and UTF-8
byte limits agree.

The refinement is local to `copy.ts`. Import deliberately supports a different
offset/zero-tail/lexical policy and is unchanged. No account, state, membership,
result binding, capability, transport or journal behavior changes. The SDK never
retries automatically. Raw `mail.call` retains per-item server errors and the
engine's historical-receipt replay policy; this stricter typed input cannot submit
a newly invalid string, even for an old UUID. Existing persisted results are not
rewritten or repaired.

Two focused fixtures cover exact accepted wire strings through40 characters,
years0000/9999 and pre-epoch values, plus rejected positions7/9/10/19, overlong
values, zero fractions and existing lexical exclusions without transport. A
retained unchanged-runtime probe and the new rejection fixture failed before the
fix; the positive fixture already passed. A first negative mock returned an
artificial invalidResponse, so it was replaced with a valid success response
before retaining the meaningful missing-rejection failure. All116 SDK fixtures
then pass (1496.539625ms); SDK types, formatting and whitespace pass. No import or
other runtime path changed.

Matching checked engine review, independent SDK review and a fresh no-send SDK/S3
journey remain qualification gates. No dev service restart, stored-date rewrite,
schema/provider/UI/production change or standard Mail claim is included here.

The existing `pnpm test:copy` journey is extended and type-checked, but remains
unexecuted until the reviewed handoff. After its original five-copy/move/replay
oracles, new raw intents test two finer-precision failures beside an exact-zero-tail
success, partial replay/conflict, all-failed state stability and a typed40-character
boundary. Source summaries and exact S3 bytes must stay unchanged. It asserts the
dev endpoint and keeps the existing fresh-tenant-only finally cleanup; no sends.
An initial fixture type check widened a true membership to Boolean; preserving
its true literal corrected the type without weakening an assertion.
