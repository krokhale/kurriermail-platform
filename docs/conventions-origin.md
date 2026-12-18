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
are not automatically refreshed. No application source or credentials were copied.
