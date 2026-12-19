# Conventions provenance

Initial baseline: local `bluecircle-platform` main at
`bfda51aef69745d50cb164b58e39486cd55fbdba`. Root instructions, workflow skills, UI reuse
principles and Next devtools configuration were adapted for this fresh repository.

Logging follows BCDF web's newer `apps/bcdf/web/docs/logging.md` and
`add-feature-logging`, including feature-owned outcomes and the released Beta Lab
operation observer. Its clinical examples, operational history, receiver/project
configuration, private access paths and deployment targets were not imported.

Removed BCDF/AIIMS app paths, patient/clinical rules, native/Expo deployment
requirements, fixed locale lists, migration/import pipelines and nonexistent
application commands. Adapted verification/review/release to cover TypeScript and
Rust while leaving engine structure and actual runtime targets undecided.

Vendored Next and design skills retain supporting references, source revisions and
licenses. Their `UPSTREAM.md` files record local adaptations; repository instructions
govern scope, browser tool permissions and environment isolation. These snapshots
are not automatically refreshed. The initial conventions commit copied no application source or credentials.

The application foundation imports independent Auth/auth-core source and its
unchanged migration chain from `kurrier-hosted` at `17521b04`, adapting only owning
package imports, pure SMTP validation and the selected UI/logging hosts. Auth
appearance/locales and the Kurrier logo are reused; the old mail store, Worker,
connectors and product implementation are not imported. Beta Lab UI `ui-v0.2.1`
and logging `logging-v0.2.0` remain released package dependencies.
