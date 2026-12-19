# Hosted metadata body-cache policy

The [agreed contract](body-cache-footprint-contract.md) removes only top-level
`bodyValues`, `textBody`, `htmlBody` and `attachments` from new Email metadata.
The retained preview, attachment boolean, header conveniences and all other keys
keep their existing values. Selected body/part reads still interpret canonical
bytes, with the existing decoding errors and bounds. This does not eliminate
parsing or temporary body allocations and does not normalize the header cache.

Both hosted Email insertion paths omit those keys before SQL parameter encoding.
Migration `0008_body_cache_policy.sql` adds a versioned INSERT/UPDATE-OF-parsed
trigger for compatible writers; it rewrites no existing rows at startup. Keyword
updates do not invoke it. NULL and non-object metadata remain invalid.

## Explicit operator command

Build `mail-engine` from this checkpoint. Configure only the existing private,
regular database URL file with owner-only permissions:

```sh
export KURRIER_ENGINE_DATABASE_URL_FILE=/private/dev/database-url
mail-engine hosted-cache preview --scope-file /private/dev/account.scope.json
mail-engine hosted-cache apply --scope-file /private/dev/account.scope.json --limit 100
```

The scope file has exactly these fields; replace the synthetic example values:

```json
{"application":"dev-application","tenantId":"00000000-0000-4000-8000-000000000001","accountId":"00000000-0000-4000-8000-000000000002"}
```

Every command checks that existing application/tenant/account relationship.
Inactive scopes are allowed for the database operator; this grants no product
mail permission. There is no HTTP/SDK endpoint, wildcard scope or background loop.
Auth/object/provider settings and native SQLite startup are not used.

Preview starts a repeatable-read, read-only transaction with a 15s statement
bound. It performs no migrations or runtime registration, including on schema7.
Its one stdout JSON receipt reports policy/mode/scope, `writeFenceActive`,
`eligibleRows` and eligible-only `jsonbValueBytesBefore`/`jsonbValueBytesAfter`.
A schema7 preview reports the fence absent without installing it.

Apply requires the complete embedded migration history/checksums and the enabled,
exact v1 trigger/function. It holds an ordinary table DML lock against trigger
DDL, uses a 5s statement timeout/1s lock timeout, and changes at most1..100 rows
(default100). Parent-first shared tenant/account locks preserve the selected
ownership relationship through commit and can briefly delay ordinary tenant
writes. It selects remaining eligible rows by UUID, locks them with
`SKIP LOCKED`, captures id/account/hash/size and updates only four-key SQL removal
under those associations. It neither reads nor writes objects.

After updating it separately counts remaining eligible rows. The committed
receipt has `rowsCompactedThisCall`, before/after byte totals for those changed
rows, `eligibleRowsRemaining` and `outcome: more|complete`. A locked row can give
zero changed and `more`; only remaining0 means complete. A subsequent explicit
call retries remaining eligibility rather than advancing a cursor. Lost output
after commit is resolved with preview/repeating apply, not a response journal.

Invalid arguments/files produce `invalidRequest`, wrong ownership `invalidScope`,
absent/incompatible/disabled policy `unsupportedPolicy`, and infrastructure or
timeout failures `unavailable`. Errors exit nonzero without a success receipt or
raw diagnostics. The finite completion event is on stderr so stdout stays a
single machine-readable receipt. No forwarding is configured; events omit scope
IDs/content, while operator receipts intentionally contain their selected scope.

A timeout/error rolls back the whole apply transaction. Existing IDs, source
hashes/sizes, flags, dates, memberships, audit rows, durable states and events stay
unchanged. This policy is not a backup or raw-object integrity inventory.
Schema8 cannot be assumed to boot an older schema7 SQLx binary; rollback needs a
compatible forward build or a separately authorized restore. There is no down
migration or automatic restore.

## Controlled capacity evidence

The [synthetic benchmark](evidence-cache-benchmark-2026-12-19.json) uses a fresh
PostgreSQL18.6/pglz database: six cohorts of128 rows each (short, repeated70KB,
varied UTF-8, attachment, empty and100-part messages). The unchanged parser
calculates metadata; the paired tables store identical IDs/columns/constraints,
indexes and compression settings, differing only by the four removed fields.
It is a deliberately body-heavy sample, not a production ratio forecast.

| Quantity, all768 rows | Legacy | Compact reference |
| --- | ---: | ---: |
| JSONB read-value bytes | 18,719,360 | 286,848 |
| Stored parsed-value bytes | 9,040,640 | 303,616 |
| Heap allocation | 679,936 | 458,752 |
| TOAST total allocation | 9,052,160 | 8,192 |
| Index allocation | 221,184 | 221,184 |
| Total relation allocation | 9,977,856 | 712,704 |

`jsonb_send` measures SQL-to-engine value payload, not HTTP or complete network
framing; the artifact separately records Rust JSON write-parameter bytes. For a
repeated body the stored legacy value is only1,150 bytes/message, while its JSONB
read value is66,217 bytes. Do not confuse compression with reduced transfer.
The `preview` itself is retained, so varied UTF-8 previews remain larger than
ASCII ones. Removal leaves unchanged API body responses and their transfer.

The actual protected apply calls (limits1,10,100) took5.42..10.13ms locally,
including fence validation, updates, a separate remaining count and commit; an
already-complete call took3.69ms. The initial remaining-count plan scanned all768
rows and took3.904ms with1,512 shared buffer hits; after omission it scanned768
compact rows in0.159ms with102 hits. Those hits include repeated accesses, not
unique pages. Large old JSONB values must be examined/decompressed even for key
presence. The profiled first100-row CTE took4.098ms, with3,458 shared hits and
146,896 WAL bytes; it is separate from the timed protected calls. Plans and
buffer/WAL details are retained in the artifact.

The rewrite initially allocated10,141,696 bytes total. Ordinary VACUUM on that
**disposable** database left1,228,800 total and the same835,584-byte heap, larger
than the compact reference. Reuse/truncation depends on page layout and vacuum;
this promises no immediate physical shrink and runs no VACUUM FULL or CLUSTER.
No maintenance command vacuums. This small warm local corpus is not a throughput,
latency or scalability qualification. The sequential remaining scan can dominate
large-account batches; retain timeouts/honest progress and measure representative
plans before changing indexes. No new index is selected.

## Qualification boundary

Author checks cover old-schema read-only preview, upgrade without row rewrite,
new-write Rust/SQL fences, exact retained fields, default Get/state equality,
locked rows, concurrent operators/flag writes/deletion/source changes, scoped
rejection, timeout/error rollback and content-free command results. The broader
HTTP and verified-TLS regression results and exact source/log fingerprints are
recorded in the checkpoint evidence after completion.

The [actual SDK before/after journey](https://github.com/krokhale/kurriermail-platform/blob/b17b2e408f4a8e36dc643a736cfeec2d9d313d88/docs/evidence/body-cache-integration.json),
owned by the application lead, passes13.204s baseline preparation and11.986s final
verification using the unchanged reviewed test. It compares default/full/summary/
header/Parse/reply/query/thread/mailbox results, all durable states, raw/decoded/
nested-part bytes and frozen draft/copy replay. Fresh replacement/import/copy
reads and current-grant denial pass. A separate readback preserves all seven
prior SES records, canonical hashes, threads and outcomes with zero new sends.

The isolated development upgrade preserves every preexisting table row and
migration1..7 checksum, adding only migration8. Only the two newly prepared
synthetic account scopes were compacted, with one limit100 call each:5 and2 rows,
JSONB value bytes73,726→2,265 and1,344→666, both complete. These are logical
value totals in a deliberately body-heavy fixture, not physical or production
savings. After fresh writes and tenant deactivation, read-only previews of both
scopes still report the enabled fence and0 eligible rows; no second apply ran.
The other engine/frontends stayed unchanged. No preexisting product account or
production compaction is selected.

[Implementation evidence](evidence-body-cache-2026-12-19.json) records65 ordinary
Rust checks, the new PostgreSQL policy journey, both existing PostgreSQL recovery
cases,96 HTTP and96 verified-TLS cases, Clippy and the capacity fixture. The author
API runs precede an operator-only lock refinement; affected operator and Rust/
build checks were rerun. The [independent exact-runtime review](https://github.com/krokhale/kurriermail-platform/pull/22#pullrequestreview-6421710059)
adds its own65 Rust/96 HTTP checks, policy PostgreSQL test, two additional CLI/
schema7/row-lock probes and benchmark, with no confirmed finding. Independent
TLS/provider/native-client runs are not claimed. Native protocols, standard Mail,
streaming, canonical convenience-cache reconstruction and production-scale
operations remain separate gates.
