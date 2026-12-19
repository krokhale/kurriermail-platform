# Existing Email update/destroy preview

This implements the [frozen contract](email-mutation-boundary-proposal.md),
[recorded before code](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7869034800)
at cab4160. It refines only the already-dispatched noncreate Email/set route.
Standard MIME creation, schema/store/history and broader submission remain separate.

## Admission, references and results

Nonempty object create still selects the unchanged vendor DraftSet path with its
existing arguments, generic reference substitution, digest and replay semantics.
Only noncreate calls use the new owning boundary. Empty/null/absent operation maps
are accepted; wrong containers and unknown arguments reject. Syntax is checked
before the original combined operation count; more than 100 returns requestTooLarge
before resolution/deduplication. No numeric or global JSON policy is added.

Native account and Email targets now use canonical UUID lookup explicitly, rather
than accepting raw UUID aliases. Valid unknown/noncanonical accounts yield
accountNotFound; targets yield per-item notFound after current Modify/guard.
Recognized unresolved target creation references remain item notFound. Raw
destination UUID value decoding retains its old policy; the typed SDK has a
canonical-only destination subset. State strings remain opaque and bounded:
null/omitted guard means no condition, while known historical guard aliases use
the same existing decoder. The response need not echo a guard's exact spelling.

Only noncreate Email/set defers creation references to the owning route. Current
Modify/guard precedes resolution and item work. Resolved update target collisions
remain a method invalidArguments exception before any mutation. Destination-map
collisions are per-item invalidProperties/mailboxIds, and child-path collisions
are invalidPatch. Keywords and user data are not resolved. Destroys deduplicate
in first-request order after their original entries are counted; overlap returns
notUpdated:willDestroy and independently attempts destroy, including missing IDs.

Supported whole-map/child keyword and membership operations reuse the existing
mutation algorithm. Malformed PatchObjects/escapes and root-child conflicts return
invalidPatch; unsupported or invalid properties return invalidProperties with
optional finite root names only. If the shared validator cannot identify the
invalid root in a multi-root patch, the optional list is omitted rather than
falsely diagnosing a valid field. Target existence is established first. Unknown,
foreign or empty final destinations are invalidProperties/mailboxIds. On this
route keywords:null resets to the default empty map. Raw unescaped slash suffix
data is deliberately preserved; this is not a new recursive pointer evaluator.

Every expected item outcome has a savepoint; unexpected database/integrity/audit
failure is serverFail and rolls back the entire method. No partially committed
UID/membership/journal/audit survives. Shared submission patches, copy cleanup,
Mailbox/set and draft replacement retain their prior helpers and error policy.
Real changes keep the same atomic counts/journal effects; successful no-ops retain
state and generate no false audit or journal. All six result fields are present,
with null empty containers and complete separate update/destroy partitions. No
replay UUID, retry, object I/O or MIME decoding is introduced.

## Owning evidence and remaining gates

Author 85 ordinary Rust tests pass in 2.11 s (12 library probes ignored), all-target
Clippy with warnings denied in 7.37 s, build in 17.41 s, formatting and source audit.
Full 133 hosted HTTP/PostgreSQL cases pass in 118.883 s; the same 133 over verified
local TLS pass in 124.960 s, not 266 distinct cases. Five new overlapping cases
pass in 5.304 s; they are not added to the full count.
These full-suite figures describe checkpoint 05f0eee. Independent review of that
checkpoint passes its own 85 Rust tests, full 133 HTTP cases in 116.022 s,
build in 10.119 s and denied Clippy in 5.386 s, but confirms the diagnostic issue
below; a passing baseline suite alone did not cover that missing assertion.

Cases 129–133 cover null/shape/count precedence, native account/target versus raw
destination aliases, opaque guard aliases and no-ops, patch errors/default reset,
local references/collisions, first-order duplicate destroys/overlap, actual partial
neighbors and fatal SQL constraint/audit failures after UID allocation and deletion.
Complete account/Email/membership/folder/UID/journal/audit snapshots prove rollback.
Malformed known-CTE source remains organizable with exact raw recovery while MIME
read still fails invalidData. Read-only/revoked access precedes item/state errors;
peer snapshots are captured after management permission changes.

An isolated old ff4 to candidate process probe passes in 1.492 s. Old vendor
create/replacement results replay byte-identically, the removed original draft
does not resurrect, and all metadata/state/raw bytes/receipt/Session snapshots
remain identical. Existing raw slash data remains a true no-op. Source audit
proves the shared patch/destroy/Mailbox suffix byte-identical; compose, submission,
copy, mail, migrations/Cargo/toolchain remain unchanged. Generic resolution changes
only by delegating the selected noncreate Email/set route to its owner.

The first focused run passed four cases before a new test compared the download
helper's (status, bytes) tuple directly with bytes. Correcting the expected value
to (200, exact bytes) changes no runtime source; the separate failed log is retained
and all five now pass. The SDK qualifier's initial overlap fixture mismatch was
found and corrected during source review before any actual run, not a runtime bug
or claimed actual failure. Engine-author SDK review passes 137 fixtures/types and
the corrected qualifier source; this is not independent review of the Rust.

Independent review found that a mixed patch with invalid keywords and valid
mailboxIds listed both properties as invalid. The route-only correction retains
single-root diagnostics and omits the optional list when attribution is ambiguous;
the shared mutation algorithm is unchanged. The new exact regression fails on
the original pinned candidate in 2.176 s, then all five affected HTTP cases pass
in 6.049 s and the same five over verified TLS in 7.223 s. On the correction,
85 ordinary Rust tests pass in 2.13 s (12 ignored), build in 9.17 s and denied
Clippy in 4.74 s. The earlier full 133 HTTP/TLS and old-process replay evidence is
reused only for the
unchanged paths. The original unchanged reviewer probe now passes in 2.379 s,
and its five affected HTTP cases pass in 5.578 s, with build 9.905 s and denied
Clippy 5.343 s; the reviewer resolved the P2. Both the expected-red and original
fixture-failure logs remain retained.

The coordinated development restart from ff4 to reviewed 6436 preserves every row
across 32 tables/247 columns, all nine migration records, four runtime configuration
hashes and binding. Exact process/binary/health were read back, no migrations or
applies ran, and the other engine/frontends are unchanged.

The unchanged reviewed 386-line SDK/S3 journey passes its first actual run in
2.909145208 s (process 3.230214833 s). Its fresh tenant covers four independent
Emails from one exact S3 source, mixed atomic neighbors, local references and
alias distinctions, default/no-op and guard aliases, duplicate deletion/overlap,
Email/Thread changes, raw bytes and current Read-only/revoked/restored access.
Only its new tenant is disabled in finally. Separate read-only proof retains all
seven prior provider records/canonical hashes/thread IDs/statuses, five delivered
and two deliveryIssue, with zero new sends.

[Revisioned evidence](evidence-email-mutation-2026-12-19.json) attributes initial
and focused author/reviewer checks, actual SDK execution and exact source/artifact/
receipt hashes. Final backend documentation/source-equivalence and engine-first
normal-main SDK integration remain workflow gates. No existing-tenant grant or
maintenance, send, frontend or production operation occurred. UI is deferred;
full standard Mail, external client authentication, MIME creation/read-only field
echo and broader Identity/Submission mutation semantics remain explicit gaps.
