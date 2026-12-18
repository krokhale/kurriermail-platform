# Kurriermail

Fresh monorepo for the paid hosted Kurriermail product. The old `kurrier-hosted`
application is a reference for features and UI; this repository starts clean.

This bootstrap contains engineering guidelines, repository skills and a pnpm
workspace definition. No application, Auth service, SDK, Rust engine, worker,
database, cloud resource or logging transport has been installed or configured.

- [Engineering instructions and workflows](AGENTS.md)
- [Architecture direction and deferred decisions](docs/architecture.md)
- [Operational logging conventions](docs/logging.md)
- [UI conventions](docs/ui.md)
- [Conventions provenance](docs/conventions-origin.md)

JavaScript/TypeScript tooling follows the BCDF baseline: Node `24.22.2` and pnpm
`12.16.1`. There are no application commands or tests yet; owning apps/packages
will declare real commands when introduced. Cargo/toolchain/crate layout is
deferred to the engine lead discussion. An independent TypeScript Auth service
will be reused through a separately selected import.

No remote is configured by this setup. GitHub planning and App publication apply
after repository access is established. Next devtools configuration is provided
for a trusted Codex project once Node/pnpm and the web application are available.
