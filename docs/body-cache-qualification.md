# SDK body-cache compatibility qualification

The engine's `omit-body-cache-v1` policy removes only `bodyValues`, `textBody`,
`htmlBody` and `attachments` from persisted derived Email metadata. Canonical MIME,
preview text, attachment indicators and header conveniences retain their existing
meaning. The engine owns the storage policy, write fence and operator CLI. The
server SDK needs no new maintenance API or alternate body store.

`apps/web/tests/body-cache.test.ts` is an explicit two-phase actual SDK journey.
It uses only a selected loopback development engine and a new synthetic tenant.
It never submits mail, connects to the engine database, migrates schemas or invokes
compaction itself. Existing provider proof jobs and other accounts are outside its
scope. Engine-side PostgreSQL/CLI/concurrency/capacity tests are separate evidence.

## Before the checked development upgrade

With the existing private test configuration loaded, select `prepare` and a new
absolute receipt filename under an owner-only directory:

```sh
KURRIER_CACHE_TEST_PHASE=prepare \
KURRIER_CACHE_TEST_RECEIPT_FILE=/private/test-directory/cache.json \
pnpm test:body-cache
```

The test seeds five source and two target messages using the old compatible
runtime: a reference-linked conversation, multipart text/binary/nested EML, a body
larger than 64KiB, malformed quoted-printable, a saved draft and logical copies.
It freezes default/full/summary/header/parse/reply/query/thread/mailbox outputs,
durable change states and raw/decoded-part hashes. Draft and copy intents have
stable mutation UUIDs. The private receipt contains synthetic data/resource IDs,
not credentials, and is created exclusively with mode 0600. The test rejects
existing receipt/scope paths before API writes. Each account gets its own
`cache.json.source.scope.json` or `cache.json.target.scope.json` file.

After the reviewed engine handoff, upgrade the isolated fixture without changing
preexisting rows or migration checksums. The new additive migration creates the
policy fence; it does not compact existing rows at startup.

## Apply only the two synthetic scopes

The assigned engine operator validates the private database configuration and runs
one bounded CLI apply for each emitted scope, retaining stdout in the matching
owner-only `cache.json.source.apply.json` / `cache.json.target.apply.json` file.
Neither the SDK test nor a product user gets that database/operator authority.
No apply against any preexisting tenant is selected by this journey.

Each apply receipt must report the exact policy/application/tenant/account,
positive `rowsCompactedThisCall` equal to that account's seeded message count,
finite JSONB-value byte totals with a smaller after value,
`eligibleRowsRemaining: 0` and `outcome: "complete"`. This prevents an unchanged
service or unapplied migration from being mistaken for successful compaction.
The operator checks the CLI's scope, fence, bounds and error behavior separately;
a forged local receipt is not database evidence.

## After compaction

Run the same committed test with `KURRIER_CACHE_TEST_PHASE=verify` and the same
private receipt path. It validates the finite operator receipts and compares the
entire SDK snapshot, including IDs/states and byte hashes, against the original.
It also verifies cached mutation replay, creates and reads a replacement draft,
imports and copies fresh mail under the new policy, checks current access denial
and deactivates only the new synthetic tenant on success. A failed verification
leaves its fixture/receipts available for diagnosis; it does not silently repeat
compaction or sending.

No new provider sends are needed. The existing seven-job canonical-hash/thread/
delivery-status verifier remains a separate read-only final gate. Successful
behavior preservation does not establish physical disk savings, streaming, full
standard JMAP, native PostgreSQL protocol parity or production readiness. Publish
only sanitized revision/count/hash/outcome evidence; private receipts stay outside
Git. Actual run results and source revisions belong in the owning PR report.

## Qualified development result

The actual SDK prepare phase passed in 13.204s on the prior runtime. After the
reviewed `db5a6cf` engine upgrade and only the two selected applies (five source,
two target rows), the unchanged reviewed `27d438d` verify phase passed in 11.986s.
All frozen outputs, states, byte hashes and saved-intent results matched. Fresh
replacement/import/copy reads and current access denial passed. The separate
seven-job provider readback matched every prior record with zero new sends.

The selected rows' logical JSONB-value payload changed from 75,070 to 2,931 bytes;
one large body dominates this seven-row sample. This is not physical disk savings,
an HTTP payload change or a production ratio. The separate controlled engine
benchmark includes compression, heap/TOAST, plans and remaining-count overhead.
See [source-attributed evidence](evidence/body-cache-integration.json). Independent
engine review passed. Final read-only previews after fresh writes and tenant
deactivation show the enabled fence and zero eligible rows for both scopes, without
another apply. The engine was merged through PR22; the SDK qualification branch
integrates that original main history without cherry-picking. Merge outcomes are
recorded on the owning PRs. Existing accounts have not been compacted automatically.
