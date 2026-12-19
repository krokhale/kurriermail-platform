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

Independent exact-source engine and SDK reviews now pass. The unchanged385-line
`pnpm test:copy` journey passed its first actual S3 run in3845.934459ms (process
4209.545167ms) at engine217. After the original five-copy/move/replay oracles,
raw new intents reject both lossy originals beside an exact-zero-tail success;
partial replay/conflicts and all-failed state stability pass. The typed40-character
boundary and its explicit replay retain exact bytes/source summaries and count7.
Only the fresh test tenant is disabled in finally; no sends or maintenance.

The preserving restart retained all32tables/247preexisting columns, all nine
migration records, four configurations and provider binding. Separate read-only
proof retains all7 original provider statuses/hashes/threads (5delivered,
2deliveryIssue), with zero new sends. [Public evidence](evidence/copy-date-integration.json)
separates engine author, independent reviewer and actual SDK checks, including
old-binary-written completed/pending receipts across a disposable restart.

An initial qualifier fixture type check widened a true membership toBoolean;
preserving its true literal corrected the type without weakening an assertion.
Final backend docs/source-equivalence and engine-first normal-main integration
are tracked in the linked PR reports. No historical date repair, schema/provider/UI/production
change or standard Mail claim is included.
