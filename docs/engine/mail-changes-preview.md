# Existing journal changes preview

Mailbox/changes, Email/changes and Thread/changes use one bounded reader over the
existing atomic journal. The [frozen contract](mail-changes-contract-proposal.md)
was [recorded before implementation](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7865504458).
Author and independent checks, the preserving development restart and actual
SDK/S3 qualification pass with [separate revision attribution](evidence-mail-changes-2026-12-19.json).
No migration, writer, shared state codec, replay receipt, SSE behavior or object
storage operation is added or changed.

Only accountId, sinceState and maxChanges are accepted. Argument shape, protocol
Id syntax and the 2048-byte UTF-8 state bound are checked first. Native accounts
require exact lowercase UUIDs. Current Read is checked before semantic cursor
validation, so revoked access does not reveal whether a bounded token decodes or
names a journal checkpoint. Read-only users retain read access.

The selected reader reuses the existing v1 decoder and requires its exact
canonical re-encoding. Zero is valid; a positive cursor must name a retained
checkpoint for that same account and kind and cannot exceed the current maximum.
Query, foreign, malformed, missing and future checkpoints yield
cannotCalculateChanges after authorization. Existing Get/set/import/copy/SSE
producers keep their actual canonical tokens. Write guards and immutable replay
results retain their shared decoder and original bytes.

Omitted/null maxChanges selects 1000. Explicit values must be positive safe
UnsignedInt values; integral represented decimal/exponent numbers are accepted,
then clamped to 1000. Zero, including negative zero, is invalid. This reuses the
selected numeric primitive without changing global decoding, Parse, Email query
or mutation digests. Precision already lost by the existing JSON decoder is not
recovered.

The reader captures current state under account access locks and selects at most
10001 fixed journal rows. An interval exceeding 10000 rows requires explicit
resync without a partial successful response. Complete checkpoints are consumed
in order; distinct touched IDs, including later cancellations, count against the
effective page bound. A first checkpoint too wide to fit also requires resync.
One bounded reduction map replaces repeated cloning of all prior touched IDs.

The existing first/last lifecycle reduction yields sorted unique native arrays.
A create followed by destroy can produce an empty net page that advances state
and still hasMoreChanges=true. Clients must follow the Boolean and cursor rather
than infer completion from empty arrays. Stable empty final pages are valid.
Mailbox includes updatedProperties=null; Email/Thread do not acquire that field.
The journal does not establish property-level count changes or authorize a later
Get merely because an ID appeared in a delta.

Discovery retains durableChanges and the existing method advertisement. Numeric
maxChangesIds=1000 and maxChangesJournalRows=10000 sit outside the Boolean feature
map and affect Session state only. Object and SSE state formats stay unchanged;
no standard Mail capability is advertised.

The SDK owns exact account/oldState binding, progress and returned-entry bounds.
It preserves RFC-permitted overlaps across lifecycle arrays and returned order;
within-list uniqueness is an explicitly selected native typed policy. Its
existing optional limit signature sends an explicit default 1000 and adds no
retry, resync loop, transport or new feature gate. Mailbox-specific count metadata
is retained separately from the Email/Thread DTO.

Owning tests are four ordinary Rust tests in hosted/changes.rs and five real
HTTP/PostgreSQL cases in hosted_changes.py, also run over verified TLS. They
exercise strict arguments and represented numbers, atomic capacity/cancellation,
actual producer and replay tokens, initial SSE states, current-access precedence,
10000/10001-row intervals and unchanged journal/raw bytes. The explicit
hosted_get_pg probe separately covers a conservative initial Get state across
concurrent source deletion and a new import, then changes recovery. Tests use
only disposable databases and local processes. Other ignored PostgreSQL/AWS
tests are not counted executed.

Author verification passes 79 ordinary Rust tests (12 library probes ignored),
all 117 hosted HTTP/PostgreSQL cases in 107.014s and the same 117 over verified
local TLS in 118.054s. The explicit conservative-Get PostgreSQL probe passes in
0.38s; warnings-denied all-target Clippy, formatting, build, Python compilation,
affected local links and whitespace checks pass. The nine-case focused HTTP run
is overlapping evidence, not nine additional cases. The initial compilation
exceeded the existing Session JSON macro's recursion budget when adding two
discovery fields; assigning those fields on the constructed value fixed it
without changing compiler limits or dependencies. Its failure log is retained.

Independent exact-source review passes 79 Rust tests, 117 HTTP cases in 103.163s,
the explicit conservative-Get PostgreSQL probe in 0.28s and warnings-denied
all-target Clippy, formatting and build. Verified TLS remains separately
attributed author evidence. No confirmed engine finding remains in this scope.

The coordinated development restart to reviewed1560 preserved all existing rows
and 247 columns across 32 tables, all nine migration records/checksums and all
four configuration files. Both engines remained healthy. No migration, apply,
grant/store/configuration change, frontend restart or send was made.

The first SDK attempt stopped before folder/upload/mail preparation on a test
assumption that optional Archive was a default folder. That source-review miss
and failure log are retained. The reviewed fixture correction uses its new live
custom A folder alongside Inbox, retaining the same strict two-folder checkpoint
oracle. The corrected actual SDK/S3 journey passed in 3.980515208s against
reviewed1560, including discovery, atomic/cancelled/continuing pages, actual
producer states and initial SSE, current Read/revocation/restoration, raw hashes
and pure-read state equality. Only its fresh synthetic tenant was disabled.
The SDK runtime remained unchanged. A separate read-only verifier retained all
seven prior provider records, canonical hashes and thread IDs: five delivered,
two deliveryIssue, zero new sends. The retained failed attempt is not counted
as a passing journey, and no engine fix or second restart was needed.

Production deployment, history retention guarantees, Identity/Submission changes,
external-client authentication, full Mail readiness and UI remain separate work.
