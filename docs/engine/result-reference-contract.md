# Batch result references

The preview feature `resultReferences` supports RFC8620 §3.7 references to earlier
method results. A top-level `#argument` is replaced by the selected value before
executing the method. The corresponding plain argument must not also be present.

`{resultOf,name,path}` selects the first earlier response with that invocation ID,
then requires its name to match. It does not scan onward for a later implicit
response with the same invocation ID. Failed calls, future IDs, name mismatches,
missing fields, invalid pointers and unresolved wildcard members return
`invalidResultReference` for that method. An argument/plain-reference collision
returns `invalidArguments`. Later calls still execute in order.

Pointers support the empty root, strict JSON Pointer `~0`/`~1` escapes and canonical
array indices. `*` maps over an array, preserving order and flattening returned
arrays as specified. A literal object key `*` is handled as an ordinary property.
Nested application data and strings beginning with `#` are not result references.

Reference paths are bounded to2048 UTF-8 bytes/64 tokens. Expanded arguments are
bounded to64KiB; an oversized expansion returns invalidResultReference before
executing the method. The resolver measures output before cloning large leaves.
Resolved resource IDs grant no access; each operation still checks current grants.

A typical batch is Email/query → Email/get(threadId) → Thread/get(emailIds) →
Email/get, using `/ids`, `/list/*/threadId` and `/list/*/emailIds` respectively.
These are result references, not creation-ID substitution. The subsequent
[creation-reference slice](creation-reference-contract.md) implements typed
bindings and Mailbox parent ordering, with remaining standard error gaps explicit.

[Exact-source evidence](evidence-references-2026-12-18.json) records54 PostgreSQL
HTTP and54 verified-TLS cases,36 Rust tests and warnings-denied Clippy.
