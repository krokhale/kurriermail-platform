# Hosted engine development

The Rust engine is `apps/engine` in the root Cargo workspace. [Source provenance](source-import.md) records the qualified import. [Contract v1](contracts-v1.md) defines the application/SDK boundary. [Acceptance checklist](implementation-checklist.md) records the selected scope.

The new `serve-hosted` command owns a separate PostgreSQL database/migration chain, application-scoped management resources and signed user-delegated JMAP discovery. Imported `serve`/CLI commands still use the old SQLite development profile. Native protocol migration to PostgreSQL is pending; do not point real mail clients at the new foundation and claim parity.

Configure private `KURRIER_ENGINE_DATABASE_URL_FILE` (0600), public verification `KURRIER_ENGINE_AUTH_CONFIG`, `KURRIER_ENGINE_HTTP_ADDR`, `KURRIER_ENGINE_PUBLIC_ORIGIN` and private blob directory `MAIL_ENGINE_DATA`. TLS uses `MAIL_ENGINE_TLS_CERT`/`MAIL_ENGINE_TLS_KEY`. Explicit `KURRIER_ENGINE_ALLOW_HTTP_LOOPBACK=1` allows only a loopback HTTP development origin; public cleartext listeners are rejected. No private signing key is held by the engine. See the contract for issuer/audience/type separation and rotation/logout limits.

```sh
cargo build --locked -p mail-engine
cargo run --locked -p mail-engine -- serve-hosted
cargo fmt --all --check
cargo clippy --locked -p mail-engine --all-targets -- -D warnings
cargo test --locked -p mail-engine
```

Real HTTP/PostgreSQL tests use their own temporary database in an explicitly selected dedicated development container. They generate ephemeral Ed25519 keys, start two application-isolated services, and drop only their run-owned database. The URL file supplies a local admin-capable development database user that can create/drop these synthetic databases; never use production connection strings.

```sh
python3 apps/engine/tests/hosted.py \
  --binary target/debug/mail-engine \
  --database-url-file /private/dev/database-url \
  --container kurriermail-engine-dev-pg
```

Add `--cert`, `--key` and `--ca` together for verified TLS instead of explicit loopback HTTP. Docker and OpenSSL must be installed. Existing protocol/DAV Python tests stay under `apps/engine/tests` and require their own synthetic TLS setup; historical native evidence retains its original source/runtime attribution.

Operational events are allowlisted structured stdout: technical operation/outcome/status, bounded elapsed time and a fresh diagnostic UUID unrelated to business/credential/session IDs. Raw errors, request bodies, paths, mail addresses/content, business IDs, tokens and SQL parameters are excluded. No forwarding is configured. Durable audit/history is stored separately in PostgreSQL and does not rely on telemetry.

The [first foundation evidence](evidence-foundation-2026-12-18.json) records eight independent PostgreSQL/HTTP cases, the same eight over verified TLS, 33 imported Rust regressions and warnings-denied Clippy with exact source/log fingerprints. The application lead also exercised the real SDK against the initial pinned HTTP fixture. This milestone implements Session/Core echo only; subsequent capabilities receive separate evidence.

The [PostgreSQL mail preview](mail-preview.md) adds real shared mail read/import/raw download, flags/moves/deletes, folders and durable changes behind the explicit preview capability. Its independent HTTP/TLS evidence is recorded separately from the first Session-only milestone.

[Preview live updates](live-updates.md) add bounded expiring state hints with durable reconnect and connected-user revocation. [Sixteen-case HTTP/TLS evidence](evidence-events-2026-12-18.json) is distinct from application/browser and native-client qualification.

[Recovery and membership hardening](recovery-hardening.md) defines removal/rejoin,
guarded import batches and the credential verification kernel. Its real PostgreSQL
probes run explicitly in addition to the ordinary Rust suite.

The [hosted Contacts/Calendar preview](dav-preview-contract.md) adds canonical
RFC resources, explicit collection grants, conditional edits, durable changes and
bounded recurrence windows. Its PostgreSQL HTTP/TLS evidence does not qualify
native Apple/Thunderbird DAV access against the hosted runtime.

[Drafts and durable internal submission](submission-preview-contract.md) add
current Send-as identities, OSS-built MIME, immutable draft replacement, private
attachments and restartable same-workspace delivery. External recipients reject
before acceptance; no provider or Internet delivery is configured by this slice.

[Rollout status](rollout-status.md) separates verified hosted API behavior,
standalone native-client evidence and the remaining pilot/deployment gates.

The next [JMAP completeness matrix](jmap-completeness.md) inventories RFC8620/8621
coverage; [thread/reply semantics](thread-reply-contract.md) define the first
conversation milestone and its deliberate immutable-ID/late-bridge behavior.

[Batch result references](result-reference-contract.md) describe ordered reads and
strict JSON Pointer/wildcard resolution independently of creation-ID support.

[Creation references](creation-reference-contract.md) define typed bindings,
Mailbox dependency ordering and the remaining preview validation limits.

[Conversation evidence](evidence-threads-2026-12-18.json): 51 HTTP and 51 verified-TLS
cases, 34 Rust tests, two explicitly run PostgreSQL probes and an old-binary upgrade
preserving metadata/IDs/bytes. Application SDK/browser evidence is separate.

[Expanded query semantics](query-contract.md) cover bounded boolean/header filters,
thread-wide flags, anchors/negative offsets, sort options and explicit full resync.

[Async AWS storage](aws-storage.md) is independent of SES, with bounded immutable
object I/O, backend fencing and current-access rechecks after remote reads.

The [isolated SES development transport](ses-dev-contract.md) adds immutable
provider binding, committed send claims, uncertain outcomes, partial inbound
routing and durable recipient feedback. Its fault/arrival probes and real-send
qualification are separate; no general domain hosting or production claim follows.

The [MIME/part-download preview](mime-parts-contract.md) implements bounded
structure projection and authorized decoded part bytes. Its [engine evidence](evidence-mime-2026-12-19.json)
records independent review plus actual SDK/S3/browser qualification, separately from the provider checkpoint.

The [cross-account copy preview](copy-contract.md) implements separate copy/cleanup
outcomes and optional durable retry under the recorded contract. Its [revisioned evidence](evidence-copy-2026-12-19.json)
records author checks, independent reviews and actual SDK/S3 qualification.

The [Email/parse preview](email-parse-contract.md) implements read-only private
upload/Email interpretation and stable nested-message part IDs. Its
[revisioned evidence](evidence-parse-2026-12-19.json) records author checks,
independent engine review, actual SDK/S3 qualification and seven-job preservation.

The [canonical header projections](header-projections-contract.md) implement
explicit root and MIME-node Get/Parse selectors with shared work limits. The
[header evidence](evidence-headers-2026-12-19.json) records author checks; independent
engine review and actual SDK/S3 qualification also pass. All prior provider jobs,
bytes and states survive the record-preserving upgrades and no-send readback.
Legacy convenience-cache equivalence remains a separate standard Mail gate.

The [body-cache footprint contract](body-cache-footprint-contract.md) defines the
next agreed storage-only policy and explicitly scoped operator compaction. Its
[read-only baseline measurements](evidence-cache-footprint-baseline-2026-12-19.json)
separate JSONB value transfer from physical TOAST savings. Implementation and
qualification are pending; no existing data is compacted by the contract.

[Metadata body-cache policy and operator maintenance](body-cache-maintenance.md)
remove four unused persisted body fields without changing canonical bytes or
header semantics. The new-write fence is additive; existing-row compaction is
explicitly scoped, bounded and separately qualified.

[Canonical header-cache design](canonical-header-cache-proposal.md) separates
versioned read conveniences from stable thread/provider/job facts. The
[agreed contract](canonical-header-cache-contract-draft.md) selects additive
schema9, new canonical writes, frozen facts, Date tuples and optional local reply
context. Its historical draft filename preserves existing links. The
[operator runbook](canonical-header-cache-maintenance.md) describes bounded
root-header reconstruction and honest partial progress. The [revisioned evidence](evidence-canonical-header-cache-2026-12-19.json)
records passing author/independent checks, the preserving development upgrade,
phased SDK/S3 qualification and no-send preservation of all seven provider proofs.
Only two new synthetic account scopes were reconstructed. Historical-account
backfill, production migration and standard-Mail/external-client qualification
remain unselected.

The [agreed Get read contract](get-read-contract-proposal.md) selects strict
per-method arguments, complete unique ID results, bounded all reads and finite
count errors over the existing model. Its historical filename is retained. The
exact frozen commit was [recorded before implementation](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7863754961);
existing MIME and Identity preview exceptions remain. [Implementation behavior](get-preview.md)
records the bounded preview; [revisioned evidence](evidence-get-2026-12-19.json)
records passing author/independent checks, actual SDK/S3 qualification and preserved
provider proofs. Production and remaining standard capability gates stay open.

The [agreed Mailbox/query contract](mailbox-query-contract-proposal.md)
inventories the existing partial read path and freezes bounded filters, tree
ordering, paging and explicit resync over the current folders. Its historical
proposal filename preserves links. The [Mailbox query preview](mailbox-query-preview.md)
documents strict arguments and shared budgets; [revisioned evidence](evidence-mailbox-query-2026-12-19.json)
records passing author/independent checks, the preserving development restart,
actual SDK/S3 qualification and unchanged seven-job provider proof. Remaining
standard capability, external-client, persistence and production gates stay open.

The [agreed mail changes contract](mail-changes-contract-proposal.md) freezes
existing Mailbox/Email/Thread journal pagination, producer-compatible cursor
validation and SDK delta binding. Its historical proposal filename preserves
links. The [changes preview](mail-changes-preview.md) documents strict arguments,
bounded checkpoint pagination and the unchanged writer/SSE codecs. Its
[revisioned evidence](evidence-mail-changes-2026-12-19.json) records author and
independent checks, the preserving development restart, actual SDK/S3
qualification and unchanged seven-provider-record proof with zero sends.
No new history/schema, standard capability or production rollout is selected.

The next [agreed Email/import contract](email-import-contract-proposal.md)
audits existing request/item errors, private upload fencing, bounded preparation,
date defaults and SDK outcome binding. Standalone [date-design evidence](evidence-import-date-design-2026-12-19.json)
settles SQLx range and original-string precision; it is not method qualification.
The exact issue record must precede runtime changes. The contract commit itself
changes no service, schema, runtime source or existing data.

The [Email/import preview](mail-import-preview.md) implements that bounded
request/item boundary, source fencing, timestamp policy and same-journal commit
semantics. Independent engine review, the preserving development restart, actual
SDK/S3 qualification and the separate seven-provider-record zero-send proof pass.
[Final evidence](evidence-mail-import-2026-12-19.json) separates author/reviewer
checks and immutable source/receipt hashes. No new storage or schema was added;
production rollout and full standard Mail remain separate.

The selected [copy timestamp precision contract](copy-date-precision-proposal.md)
records a disposable reproduction of original fractional digits lost before the
existing Copy microsecond check. [Agreement preceded code](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7867544990);
the [implementation checkpoint](copy-contract.md#original-fraction-correction-checkpoint)
records affected HTTP/TLS, existing PostgreSQL and actual old-receipt replay
checks. Independent engine review, actual no-send SDK/S3 qualification and the
separate seven-provider-record readback pass. [Final evidence](evidence-copy-date-precision-2026-12-19.json)
records the preserving restart to 2170534, scoped versus reused checks and exact
source/receipt hashes. Import/global Date policies and historical data remain
unchanged; no production rollout follows.

The [Email/query boundary contract](email-query-boundary-proposal.md) was frozen
and recorded before code, including raw omitted/null limit 1000 and explicit SDK
50 preservation. The [implementation checkpoint](email-query-preview.md) retains
the existing evaluator. Author HTTP/TLS, independent engine review, old-to-new
policy probe and actual no-send SDK/S3 qualification pass. [Final evidence](evidence-email-query-2026-12-19.json)
records the preserving restart to ff4aa8f and separate seven-provider-record proof.
All existing rows/history/configuration and provider hashes/threads/statuses remain
equal; no new search/history/schema or production rollout is implied.

The [Email update/destroy boundary contract](email-mutation-boundary-proposal.md)
is jointly frozen, with [disposable pre-implementation evidence](evidence-email-mutation-design-2026-12-19.json).
Its exact revision was recorded in the issue before runtime work; vendor draft
creation, shared cleanup/submission helpers and raw slash compatibility remain
explicitly separate. The [implementation checkpoint](email-mutation-preview.md)
passes author Rust/HTTP/TLS checks and old vendor replay compatibility. Independent
focused acceptance, the preserving development restart and actual no-send SDK/S3
pass; [revisioned evidence](evidence-email-mutation-2026-12-19.json) separates broad
baseline and focused correction checks. All prior rows/history/configuration and
seven provider records remain preserved. No production rollout follows.
