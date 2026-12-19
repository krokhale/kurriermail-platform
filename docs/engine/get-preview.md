# Existing Get read preview

The [frozen contract](get-read-contract-proposal.md) defines the five existing
Mailbox/Email/Thread/Identity/Submission reads. The implementation adds no schema,
storage, writer or background task. It is a preview pending independent review
and actual SDK/S3 qualification; standard Mail/submission stays unadvertised.

The preview advertises `features.getAll` for bounded null/omitted IDs, including
Email and Thread. After current account access, select at most101 records to
distinguish <=100 success from overflow. More than100 yields requestTooLarge;
there is no partial all-result. Explicit arrays validate every Id's syntax before
the100-entry limit, then deduplicate exact tokens in first-request order. Syntactic
unknown/native-UUID-alias tokens never alias canonical IDs and appear once in
notFound. Properties[] still returns id; omission/null preserves method defaults.
Metadata-only requests and empty selections perform no object I/O.

Each method accepts only its own arguments. Email's body flags/field list and
UnsignedInt cap are non-null when supplied. Unknown properties, invalid selectors
and malformed arguments fail invalidArguments. Object-count requestTooLarge is
distinct from the preview's tooLarge source/work errors. Keep the documented
Identity total-authorized100 cap before explicit filtering, with finite
tooManyIdentities; that preview exception is not silently removed. Submission
overflow now returns requestTooLarge; legacy tooManyObjects remains safely routed.

The selected maxBodyValueBytes numeric correction preserves exact integer-token
values and accepts decimal/exponent integer values after the existing JSON
decoder. It normalizes that field once before typed Get decoding; no strings are
coerced. Existing decoder precision loss near2^53 is retained as a preview limit.
The fix does not recover raw-token precision or change global parsing, Parse,
queries, serialization or mutation digests. Near-boundary checks establish public
Get acceptance and the same64KiB preview cap, not lexical exactness.

Email defaults contain24 properties, excluding headers, bodyStructure and vendor
reply context. Current body decomposition, strict decoding and64KiB preview cap
remain. MIME/header reads share the existing budgeted projector,16MiB aggregate
source limit and64MiB work budget, with current source/hash/size and access checks
after work. Capacity leases stay owned through asynchronous I/O and blocking CPU.
The duplicate unbudgeted per-message Get projector has been removed; metadata
summaries retain their database-only path. No cache is repaired by reading.

Null/all Email captures selected IDs and initial state together. After concurrent
deletion, a selected record can disappear from the list while notFound stays[].
The returned state remains conservative: additions/mutations outside the captured
view remain discoverable through changes from that state. Missing/corrupt backing
objects fail serverFail rather than disappearing as absent data. This is not a
cross-method atomic snapshot.

The TypeScript SDK keeps its explicitly narrower lowercase canonical-UUID input
subset and existing facade signatures/projections. Complete/disjoint account-ID
binding is SDK-owned; no retry, new null/all helper or fabricated full Email is
selected. The outer Request compatibility policy, broader creation-reference
resolution, full body/search/MIME creation, external-client credentials and native
PostgreSQL adapters remain separate gaps.

Author checks use the owning Rust suite and `apps/engine/tests/hosted.py`, including
the Get cases in `hosted_get.py`. The explicit `hosted_get_pg` test requires a new
run-owned loopback `engine_get_test_*` database via the existing private URL-file
environment. It rejects other stores. That probe gates an all-read object load,
deletes the captured Email and imports a new one, verifies initial state plus
changes recovery, then checks no-object metadata/empty reads, backing failures
and grant revocation. It makes no provider call. Existing development services,
seven provider proofs and frontends remain unchanged until a coordinated,
independently reviewed preservation handoff.
