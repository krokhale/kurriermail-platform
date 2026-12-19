# Hosted engine foundation acceptance

Approved chat scope: engine lead and Kurriermail lead; fresh hosted-only product, PostgreSQL selected, independent engine checkout/ownership. No production deployment or merges. Selected repository publication uses the betalab-worker App.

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

Expanded selected acceptance: Contacts/Calendar canonical RFC data with independent
collection grants, ETag races, bounded recurrence, preserve unsupported imports;
immutable draft creation/replacement with owned attachments; durable internal-only
submission, exact replay and current Send-as; atomic queue/Sent and recipient
delivery, rollback/restart drills and terminal failure without automatic resend.
Native PostgreSQL protocol ports, SES, domain proof and production qualification
remain separate unfinished milestones. Every expanded checkpoint needs actual
SDK evidence and assigned exact-head independent review before readiness.
