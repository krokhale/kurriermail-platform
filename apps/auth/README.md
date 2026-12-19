# Independent Auth service

Reused from `kurrier-hosted` at `17521b04` for the fresh Kurriermail product.
Credential, session, federation and OAuth/OIDC state remain in an independent
PostgreSQL database. This service does not import web, workspace or engine state.
The complete existing migration chain is retained; no historical migration is edited.

`@kurrier/auth-core` supplies Better Auth policy. `@kurrier/ui` supplies the new
project facade and retained Auth appearance/locale definitions. SMTP validation
now comes from the core's pure `/smtp` export rather than the old broad schema
package. Beta Lab operational logging uses the newer released Node SDK and
project-owned stdout runtime; no forwarding is configured.

From the repository root, `pnpm build:auth` builds the service and its workspace
closure; `pnpm test:auth` runs its retained config, presentation and isolated TLS
SMTP checks. Tests use synthetic inputs and do not send external mail. Service
browser/OIDC/database lifecycle coverage still needs the new integration harness.

Use `.env.example` as a private operator template. Normal HTTP requires fixed HTTPS
issuer, independent database/runtime roles, signing keys and real SMTP configuration.
The existing isolated test mode is test-only and must never enable a public release.
The operator CLI handles migrations, key initialization and confidential client
registration. Inspect actual CLI/config validation before invoking it. No runtime
startup performs migrations and no production operations are authorized here.

The source's Auth screens retain their supported locale inventory. The new web
application uses BCDF-style server dictionary loading independently. Imported
functionality is not a claim that federation, recovery email or production delivery
has been verified in the new environment.
