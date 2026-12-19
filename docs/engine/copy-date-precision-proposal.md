# Frozen copy timestamp precision correction

Agreed selected contract, from reconciled main
`a248bb3b946f806b3f92c0539d8d5efa8a4ddb0f`. The selected scope is one defect
in the existing [copy preview](copy-contract.md): original fractional digits
beyond Chrono's retained precision can disappear before its microsecond check.
No runtime edits, shared development restart or schema change are included in
this documentation checkpoint. The exact frozen revision must be recorded in
issue #5 before the first runtime edit; the PR report links that durable record.

## Reproduced behavior

A real HTTP/PostgreSQL probe used the unchanged main engine and immutable tested
89f binary in its own disposable database/local processes. It imported one source
and copied four independently named items to a different account. Both invalid
precision items were accepted:

| Input suffix | Current stored suffix | Selected result for a fresh item |
| --- | --- | --- |
| `.1234560001Z` | `.123456Z` | invalidProperties, receivedAt |
| `.0000010001Z` | `.000001Z` | invalidProperties, receivedAt |
| `.1234560000Z` | `.123456Z` | success, same exact instant |
| `.123456Z` | `.123456Z` | success, same exact instant |

The expected-red original-precision assertion failed in 1.245 s after collecting
all four results. This is a confirmed acceptance/storage precision defect, not a
proposal to reject valid zero tails. [Design evidence](evidence-copy-date-design-2026-12-19.json)
records the source, binary and private log hashes without fixture identities.
The first driver selected an unsupported system OpenSSL and ran zero tests;
the corrected established Homebrew tool was used for the retained reproduction.
Both disposable attempts cleaned up their own resources. Neither used the shared
provider fixture, sent mail or changed any existing grant.

## Selected engine delta

Keep the current Copy-specific receivedAt rules and parsing sequence, adding only
an original-string precision admission check before Chrono loses digits:

- The optional value must still be a string of at most 40 UTF-8 bytes, have `T`
  at byte 10 and end in uppercase `Z`. The existing
  `DateTime::parse_from_rfc3339` remains the lexical/calendar/range decoder.
- If a fractional component exists, inspect its consecutive original ASCII
  digits. Every digit after the sixth must be `0`. Do not trim, round, normalize,
  truncate or replace the caller's string. Do not use a floating-point number,
  JavaScript Date or parsed nanosecond value to decide original precision.
- Retain the existing parsed nanosecond conditions as well: reject leap seconds,
  non-microsecond values and any written fractional component whose value is
  zero. Omission preserves the source date. Whole seconds and nonzero exact
  microseconds remain accepted; extra zero digits on a nonzero fraction remain
  accepted when the existing length and lexical checks permit them.
- Return the same per-item
  `{type:"invalidProperties",properties:["receivedAt"]}`. Invalid neighbors do
  not discard valid copies, and an all-failed request remains a no-op. Error
  precedence for other invalid fields, method arguments, accounts and grants
  stays unchanged.

Use a tiny local predicate at the existing Copy boundary. Import has a deliberately
different lexer, offset and zero-fraction policy; its original-string check stays
byte-identical. No generic Date abstraction, shared parser, JSON/token decoder,
new dependency or global timestamp policy is selected.

The native UTC/zero-fraction shape follows [RFC8620 section 1.4](https://www.rfc-editor.org/rfc/rfc8620.html#section-1.4).
Microsecond storage granularity and the 40-byte cap remain existing preview
limits. [RFC8621 section 4.7](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.7)
permits receivedAt metadata overrides during copy; this correction does not alter
the canonical message or add a full standard Mail claim.

## Journal, bytes and compatibility

Preserve the existing two-phase copy/cleanup operation, method and per-item result
shapes, exact request digest, mutation UUID scope and current-permission checks.
The original resolved JSON request still defines the fingerprint; accepted input
strings must not be rewritten before hashing. The SDK never retries automatically.

An already persisted same-fingerprint receipt is replayed before fresh item
validation, as now. Historical copies and their stored timestamp/result/IDs are
not rewritten or recreated. Completed receipts replay unchanged; pending cleanup
continues under its existing permission/state/destination-safety rules. The new
guard applies only when preparing a new item, including a fresh UUID or a raw
standard request without a journal. Reusing a UUID with changed request bytes
still conflicts. A newly rejected partial result remains terminal for its UUID.

Copy remains metadata-only, with no object load, MIME reinterpretation, new store,
schema, state format or capability. Source/destination raw bytes, source dates,
logical IDs, thread/frozen facts and existing accepted submissions are untouched.
No cleanup semantics, access scope or existing fixture grant changes are selected.

## SDK subset and acceptance

Keep the public copyMessages signature, existing Zod preflight failure type,
caller-stable UUID/frozen guards and transport/capability selection. Retain the
existing typed UTC ISO lexical subset, adding the native 40-byte, exact original
microsecond and existing nonzero-fraction/leap restrictions without rewriting
valid strings. Invalid typed input must make no transport call. No import/global
SDK Date schema changes, account/state/map changes or extra transport owner.

Required checks before a reviewed checkpoint:

- Re-run the unchanged retained HTTP reproducer: only its two exact controls
  succeed; both previously accepted invalid items return the finite receivedAt
  error. Verify valid-neighbor raw bytes and stored microseconds.
- Cover ordinary six-digit/whole-second values, nonzero fractions with zero tails
  through the 40-byte boundary, nonzero digits at positions 7/9/10/19, values just
  beyond the length limit, offsets/lowercase/zero fractions/leap/malformed values.
  Existing rejection and lexical policies must remain unchanged.
- Exercise mixed and all-failed item results, current guards, partial journal
  replay/changed-digest conflict and separate cleanup behavior. Retain an isolated
  receipt actually written by the old binary, restart only that disposable test
  process on the candidate, and confirm exact historical replay with no new copy.
- Run owning Rust/Clippy/format and affected copy HTTP/TLS checks. Reuse unchanged
  broad import/read/access/journal evidence honestly; repeat broader checks only
  for changed inputs or concerns. SDK owner supplies mocks and a fresh synthetic
  no-send actual journey after an independently reviewed coordinated handoff.

No shared service upgrade, existing-account data change or new send is selected
at this frozen documentation checkpoint. A later development handoff still requires exact-source
peer acceptance and preservation checks. Production and UI remain out of scope.
