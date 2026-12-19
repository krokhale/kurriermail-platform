# Engine source import

Imported tracked source from `krokhale/mail-engine` commit `c9ca407a9e9ad4087fb2b59887bcbb6d8457724d` (base main `c9bdd2a4956e9b48cf522f1fd7a2fbe086e761cc`). PR #26 contributes tests/docs only; runtime is the merged PR #25 runtime. Source repository remains unchanged. No private profiles, credentials, native client data or build artifacts are imported.

The original crate lives at `apps/engine`; the workspace lockfile and toolchain pin move to the monorepo root. Existing source, protocol tests and historical documentation retain their original qualification attribution. This import does not turn the captured SMTP prototype into an Internet service or establish PostgreSQL/protocol parity. Hosted PostgreSQL, management and JMAP behavior is qualified separately as it is implemented.

The original deployment prototype uses SQLite, local-only endpoints and captured SMTP. It is a temporary migration baseline, not a second supported hosted metadata backend. Hosted metadata is PostgreSQL in an engine-owned database and migration chain. No existing customer data or old Kurrier resource IDs are migrated by this bootstrap.
