# Hosted engine foundation acceptance

Approved chat scope: engine lead and Kurriermail lead; fresh hosted-only product, PostgreSQL selected, independent engine checkout/ownership. No production deployment or merges. Remote/App publication awaits new-repository access.

- Preserve imported source provenance and existing behavior coverage.
- Engine owns PostgreSQL migrations and canonical accounts, addresses, grants, logical Emails/memberships and durable changes.
- Agree exact management/JMAP/delegation contracts with the TS SDK owner before dependent implementation.
- Separate management privileges from user content access; validate issuer/audience/purpose/expiry and current tenant/principal/grants.
- Check cross-tenant reads/writes, stale/revoked grants, idempotent retries/conflicts and concurrent operations against a real disposable PostgreSQL store.
- Prove SDK-to-service behavior with the app lead; label partial JMAP capabilities and protocol-port gaps honestly.
- Keep Rust structured telemetry allowlisted/stdout-only and separate from durable audit/change records; no content/addresses/business IDs/secrets in telemetry.
- Run appropriate fmt/Clippy/build/tests, migration/HTTP/protocol checks and inspect intended files/whitespace. Reused baseline evidence retains original source attribution.
- Preserve native profiles and other services; isolated disposable stores/ports only.
- Commit only apps/engine, Cargo root/toolchain files and docs/engine. Coordinate integration by local fetch/cherry-pick; no edits to the lead's checkout.
