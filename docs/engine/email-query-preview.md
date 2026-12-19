# Existing Email query boundary preview

This implements the [frozen contract](email-query-boundary-proposal.md),
[recorded before code](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7868188500)
at ba2ac4e. Both methods already dispatched; this completes a selected argument,
capacity, window and explicit-resync boundary over the existing query evaluator.
No search index, schema/store/history, MIME read or mutation operation is added.

## Inputs, results and preserved policy

Email/query accepts only its nine selected arguments. Nullable filter/sort/anchor
and limit retain their defined forms; position/anchorOffset and Boolean flags are
non-null when supplied. Native account UUIDs must be canonical. Syntax-valid
unknown or noncanonical anchors still mean anchorNotFound after current Read;
mailbox-filter UUID decoding is unchanged. Used text, condition grammar and sort
requirements remain the existing bounded subset.

Only position/anchorOffset/limit, minSize/maxSize and queryChanges.maxChanges reuse
the established represented-number decoder. Exact integer paths remain; integral
decimal/exponent values are handled after the existing JSON decoder. No string
coercion, global parser, write/digest or Date-filter change. Already lost lexical
precision near the safe range is not recovered by this method.

The intentional raw-default amendment is omitted/null limit → 1000. Explicit zero
still returns no IDs, larger safe limits clamp to 1000 and the enforced limit is
returned. The matching typed SDK sends explicit 50 on omission/undefined, preserving
typed caller results; explicit null/numbers remain forwarded unchanged. Public
optional query fields and the seven-call page's explicit limits remain unchanged.

All 17 conditions, six comparators, depth-eight/64-unit bounds, fixed SQL predicates,
literal cached-header matching, canonical/legacy sentAt expressions, null placement,
UUID ties, collapse-before-anchor and query-v3-Email production remain authoritative.
The same query-plan builder validates queryChanges without executing the candidate
SELECT. Structurally valid collations are ignored for non-string sort properties;
wrong types are invalid. No new string/phrase/folding/Date semantics are implied.

One fixed-column id/thread_id SELECT retains the 10001 sentinel and 10000 matching
uncollapsed candidate cap. Overflow now returns truthful tooManyObjects instead
of unsupportedFilter, even when collapse or zero window would return fewer IDs.
No parsed JSON payload is transferred, and this is not a scan/latency/heap claim.
Window arithmetic stays within safe JSON integers; an anchor-derived positive
position above that range rejects rather than overflowing or inventing a clamp.
Empty positions beyond total remain valid. total appears only when requested.

Email/queryChanges accepts its exact standard arguments plus collapseThreads,
including bounded opaque sinceQueryState, nullable maxChanges/upToId and the same
filter/sort grammar. Zero maxChanges is valid here. After validation/current Read,
all bounded tokens require cannotCalculateChanges/full resync. No token lookup,
history, fake empty diff, result total or state mutation is introduced. Revoked
access is not hidden behind a generic resync. Object /changes remains separate.

Numeric maxEmailQueryCandidates=10000 and maxEmailQueryLimit=1000 are outside the
Boolean feature map. Existing method/advancedQuery negotiation remains sufficient.
Capability-sensitive Session state changes; query-v3 and object states do not.

## Owning evidence and remaining gates

Author checks pass 85 ordinary Rust tests in 2.26 s (12 ignored), all-target Clippy
with warnings denied in 6.80 s, formatting/build (14.37 s), Python compilation and
source audit. Full 128 hosted HTTP/PostgreSQL cases pass in 114.415 s; the same
128 over verified local TLS pass in 123.295 s, not 256 distinct cases. Eleven
overlapping focused cases pass in 11.178 s and are not added to those totals.

Cases 124–128 cover strict/null/default/alias and selected numeric fields, safe
windows, private arguments/logs, exact resync validation/current Read, interleaved
query→delete→Get missing selections and 10000/10001 capacity before collapse.
The capacity fixture clones valid cache/source fingerprints, memberships/UID
frontier and atomic journal checkpoints only inside its disposable test scope.
Existing query cases retain predicates, Date boundaries, ties and literal text;
case 111's raw-default expectation was intentionally amended from 50 to 1000.

An old-to-candidate isolated-process probe passes in 1.458 s: all explicit windows,
filters/order/canonical Date/collapse outputs, query-v3 tokens, Email/Thread/Mailbox
states, canonical bytes and row/journal snapshots remain identical. New raw default
equals the prior null limit; explicit 50 equals the prior omitted behavior. Only
the added discovery limits and Session state differ. No shared fixture was used.

Source audit proves the predicate byte-identical after removing only selected
numeric admission and a mutable binding, and the fixed selection/order SQL
byte-identical after parameter substitution/indentation extraction. Shared state,
Get, Mailbox query, cache, changes/events, migrations, Cargo and toolchain are
unchanged. The first compile supplied an obsolete SQLx QueryBuilder lifetime;
the pinned 0.9 API takes no lifetime, corrected without dependency or behavior
change. Its failed log remains separate; final-source checks pass.

Independent exact-source review at ff4aa8f passes its own 85 ordinary Rust tests
(12 ignored), full 128 HTTP cases in 111.993 s, build 13.26 s, all-target denied Clippy
5.65 s, formatting and source audit. Its independent predicate equality check agrees
with the author audit. Verified TLS and old-to-new process evidence above remain
separately attributed author checks, not additional reviewer execution.

The coordinated development restart from 217 to ff4aa8f preserves every existing
row across 32 tables/247 columns, all nine migration records, four runtime configuration
hashes plus binding. There are no migrations/applies or changes to the other engine
and frontends. Exact process/binary and health were read back before SDK execution.

The unchanged reviewed 572-line SDK/S3 journey passes its first actual run in
3.816276208 s (process 4.190687708 s): 61 independent Emails from three exact S3 sources,
all 17 conditions/six sorts, windows/defaults/collapse/full 55-member Thread flags,
pure-query state/metadata/raw-byte stability, ordered delete→Get missing selection
and cached-reader revocation/restoration against post-ACL baselines. Its fresh
tenant is disabled in finally. Separate read-only verification retains all seven
prior provider records/canonical hashes/threads/statuses, five delivered and two
deliveryIssue, with zero new sends. SDK runtime 130-fixture/type checks and qualifier
source review are engine-author SDK review, not independent review of the Rust.

[Revisioned evidence](evidence-email-query-2026-12-19.json) links exact source,
review, artifact and private receipt hashes. Final documentation/source-equivalence
acceptance and engine-first normal-main SDK integration remain workflow gates.
No existing-tenant grant/maintenance, send, frontend or production operation
occurred; new synthetic-scope grants/mutations belong only to qualification.
Full Mail, external-client authentication, search/MIME creation and native
PostgreSQL protocol adapters remain separate; UI is maintainer-deferred.
