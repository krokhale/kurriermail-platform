# Mailbox query preview

The [frozen contract](mailbox-query-contract-proposal.md) completes the existing
Mailbox/query read path over current folders and Read grants. The exact agreement
was [recorded before code](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7864673048).
Author checks, independent engine/SDK review, the preserving development handoff
and actual SDK/S3 qualification pass with [exact revision attribution](evidence-mailbox-query-2026-12-19.json).
No schema, store,
order/subscription writes or query-history implementation is added.

Discovery uses preview.features.mailboxQuery. Numeric limits live
outside the Boolean feature map: maxMailboxQueryCandidates=10000,
maxMailboxQueryLimit=1000,maxMailboxQuerySourceBytes=8388608 and
maxMailboxQueryWorkBytes=67108864. Session state includes the capability change.
This does not advertise standard Mail.

Five conditions cover exact nullable parentId/role, literal Unicode-casemap name
contains, hasAnyRole and isSubscribed, with the contract's depth8/shared64-unit
Boolean grammar. Name/sortOrder comparators use stable UUID ties. The existing
projections remain sortOrder=0/isSubscribed=true; filters/sorts do not invent
new persistence. Explicit null is accepted only for nullable arguments/terms.
Unknown arguments (including collapseThreads), malformed values and unsupported
filters/sorts retain distinct finite errors.

Tree sorting uses iterative sibling ordering/preorder over the entire account
forest before removing filtered nodes. Tree filtering computes ancestor matches
once per node and works independently of tree sorting. No recursive ancestor
walk or assumed32-level folder limit is used. A corrupt forest fails serverFail
only when either tree option requires it; no cross-account parent lookup or repair.

Candidate overflow is tooManyObjects, before filtering. One materialized SQL
statement captures the bounded candidates, checks their cumulative name/role
bytes and conditionally transfers text from the SAME snapshot. Direct SQL growth
cannot occur between a separate cap check and unguarded transfer. Source overflow
is tooLarge. Original text, roles, retained clones and folded text share one work
budget; the shared titlecase+NFKD primitive is charged before each output character
is appended. Existing DAV fold callers retain their output semantics.

Mailbox-only numeric arguments reuse the represented-JSON-Number policy already
used for Get's selected body limit, now through one primitive. Integral decimal/
exponent forms and negative zero are accepted; raw-token precision is not
recovered and global decoding, Email query/Parse and mutation digests are unchanged.
Anchors apply after final filter/sort/tree order. Checked arithmetic rejects a
combined anchor index/offset above the protocol safe-integer range as the explicit
preview edge; other out-of-range positions return an empty window.

Omitted/null limit clamps to1000; explicit0..1000 is honored, larger values clamp.
The response limit is present only when supplied/clamped by the server. total is
present only when requested. query-v3-Mailbox invalidates old query policy tokens
without generating object changes; Email query-v3 and its default50 are unchanged.
QueryChanges validates its own standard arguments and current access before
cannotCalculateChanges/full-resync, never invented empty diffs. Literal parent
creation references remain an explicit preview gap; result references can supply
concrete IDs.

The SDK owner adds queryMailboxes/getMailboxListPage to the existing client.
The latter sends an explicit default50/maximum100 query and a result-reference
Get in one request, retaining separate states and legitimate missing selections.
No atomic snapshot, retry, splitting, implicit pagination or UI is claimed.

The compatibility Kernel.mail_query(Mailbox) entry delegates to the same owning
Mailbox evaluator. The obsolete second Mailbox SQL/filter/sort/state branches
have been removed; unsupported internal kind strings reject explicitly. The
remaining Email SQL/default/window/state behavior is unchanged. This cleanup is
separately checked after the full-suite baseline, not reported as a reproduced
functional vulnerability.

Owning tests: `hosted_mailbox_query.py` in the ordinary hosted HTTP/TLS harness;
unit and explicit PostgreSQL probes in `hosted/mailbox_query.rs`. The ignored PG
probe requires a new run-owned loopback engine_mailbox_query_test_* database
through KURRIER_ENGINE_TEST_DATABASE_URL_FILE. It preserves actual schema/index
constraints while exercising concurrent aggregate text enlargement, suppressed
payload transfer, Unicode expansion,10000/10001 capacity and current-grant denial.
It touches no shared fixture, provider job or object store. Author baseline bce
passes75 ordinary Rust tests,112 HTTP cases,112 verified-TLS cases, the explicit
PG probe and warnings-denied Clippy. Focused cleanup505 passes75 Rust,12 affected
Email/Mailbox HTTP and12 verified-TLS cases plus the extended PG probe. The full
baseline is reused for unchanged paths; no full112 final-source rerun or addition
of overlapping counts is claimed. Other ignored tests are not counted executed.
The first growth fixture hit the real name-index limit before reaching the read
guard; its retained failure was corrected to many index-safe names without
relaxing schema constraints. Compilation-only inference/SQL-safe wrapper issues
were corrected before final checks. Detailed attribution is in the evidence and
single PR report.

The selected development restart to reviewed505 preserved all existing rows and
247 columns across32 public tables, all nine migration records/checksums and four
existing runtime configuration hashes. No new migration, apply, grant/config/store
change, frontend restart or send was made. The other engine remained healthy.
The unchanged reviewed SDK qualifier passed against actual discovery and S3:
105-folder paging, filters/tree/windows, pure-read state/byte equality, guarded
fresh-scope hierarchy changes and current-grant denials. Only its new synthetic
tenant was disabled finally. A separate read-only verifier preserved the complete
seven prior provider records, canonical hashes and thread IDs: five delivered,
two deliveryIssue, zero new sends. This is bounded development qualification.

External-client authentication, standard capability readiness, remaining Mailbox
writes, body/search/MIME creation and native PG adapters stay separate inventory
items. Author tests use disposable stores; only the separately reviewed preserving
development restart changed the selected running service.
