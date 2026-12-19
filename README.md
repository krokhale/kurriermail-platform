# Kurriermail

Fresh paid hosted mail monorepo. The old Kurrier product guides features and UI;
BCDF supplies engineering conventions. This repository uses Next.js, shadcn,
Mantine and released Beta Lab UI/logging packages, with independent Auth and a
server-only TypeScript engine SDK.

- [Engineering instructions](AGENTS.md)
- [Architecture and capability status](docs/architecture.md)
- [Local development](docs/local-development.md)
- [Application implementation and verification](apps/web/README.md)
- [Independent Auth](apps/auth/README.md)
- [Engine SDK](packages/engine-client/README.md)
- [JMAP and SDK completion](docs/jmap-sdk-completion.md)
- [Reviewed stack integration](docs/main-integration.md)
- [UI conventions](docs/ui.md), [logging](docs/logging.md), [provenance](docs/conventions-origin.md)

Node `24.22.2`, pnpm `12.30.1`; exact dependency versions are in the manifests and
lockfile. pnpm owns TypeScript workspaces and Cargo independently owns Rust.
The engine foundation is developed on its own branch and independently deployed.

The local application supports verified sign-up/sign-in, workspaces, members and
invitations, explicit mailbox access assignments, real engine-backed mail reading,
read/star state, moving messages to Trash and authenticated update hints. The engine
also supports immutable drafts and durable delivery within one workspace, with a
plain-text compose flow and separate acceptance/delivery status.
The mail API is explicitly a capability-discovered preview. The
[isolated provider integration](docs/provider-transition.md) has real SES
sending/receiving and private S3 storage qualified with synthetic development
addresses. MIME/attachment reads and the server SDK's cross-account copy have
separate [MIME](docs/evidence/mime-integration.json) and
[copy](docs/evidence/copy-integration.json) evidence. Read-only nested-message
[parsing](docs/evidence/parse-integration.json) retains private source access without
creating mailbox records. Explicit canonical
[headers](docs/evidence/header-integration.json) are qualified through the server SDK
without changing stored mail or the legacy summary cache. General domain onboarding,
production billing, full standard JMAP and hosted native-client PostgreSQL parity
remain unfinished; the bounded dev integration does not qualify production hosting.
Contacts and Calendar use real engine-owned vCard/iCalendar collections, explicit
grants, conditional editors, durable changes, a month grid and phone agenda.
Native hosted CalDAV/CardDAV and scheduling are not implied by this preview.

The [body-cache policy](docs/body-cache-qualification.md) removes four redundant
derived fields from new hosted metadata and provides bounded, explicit operator
compaction for selected existing accounts. Actual SDK/S3 qualification preserves
mail behavior and prior provider proofs; canonical bytes remain in object storage.

The maintainer has authorized merging reviewed platform/SDK work. The
[integration report](docs/main-integration.md) records the preserved stack and
deferred UI evidence. No customer migration or production deployment is included;
all local users/messages are synthetic and isolated.
