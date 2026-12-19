# Auth core

Server-only Better Auth policy/schema factory reused from `kurrier-hosted` at
`17521b04`. The independent `apps/auth` host supplies explicit database/configuration
and notification dependencies. Core imports no Mail workspace, engine or web runtime.

Public exports are `.`, `/schema` and pure SMTP validation `/smtp`. Browser
resolution is denied. The service retains its original additive migration chain.
Identity from this service is not authorization to access Mail resources.

Run `pnpm --filter @kurrier/auth-core build` or `check` from the monorepo. New
integration verification is described by the Auth host; source-repository test
claims are not transferred to this checkout. Better Auth/provider/adapter versions
must stay aligned and configured policy must be tested after upgrades.
