# Reviewed platform stack integration

The maintainer authorized agents to commit, create PRs and merge qualified work
without waiting for another approval, and deferred UI work for the current
platform/SDK architecture phase. This integration preserves the reviewed work in
PRs [4](https://github.com/krokhale/kurriermail-platform/pull/4),
[8](https://github.com/krokhale/kurriermail-platform/pull/8),
[10](https://github.com/krokhale/kurriermail-platform/pull/10) and
[12](https://github.com/krokhale/kurriermail-platform/pull/12), together with the
subsequent already-merged SDK, engine and development-infrastructure PRs.

The earlier Ready PRs were merged into their feature-branch bases. At the start
of this integration, main `156f2fc1db4da90bbbf1477d73ea292f1b1aaa7a` contained
the engine foundation, while the latest application and engine work remained on
descendant branches. One main-targeted integration preserves all those heads and
the original engine lineage. It does not reimplement the reviewed features.

## Source and ancestry

All application, package, Cargo, dependency, script and test files exactly match
the final qualified application head `e8ae778612006b8975800992e58eae2d68bd93c2`.
Its engine runtime is `2c0c8a546b0fc68deb12a98feda852636d45bdd5`; engine-owned
documentation matches `9ecd5463a2f6d084674a7fc274d1a2cb9f938894`.
The only added implementation files relative to that application head are the
three development-infrastructure files from reviewed PR9, byte-identical to
`53df58e96c7766039ee7a417575b8d693b2d6675`. Integration documentation and the
maintainer-authorized merge workflow are updated separately.

The merge preserves the current remote heads of the foundation, JMAP SDK,
provider SDK, MIME SDK, copy SDK, parse SDK and header SDK branches, as well as
the original engine header head. Initial add/add engine-history conflicts were
resolved to the already-qualified final source; the assembled tree was compared
against that source before committing. Later ancestry-only merges changed no
files. No force push, history rewrite or running-checkout switch was used.

The sanitized [integration evidence](evidence/main-integration.json) records full
source IDs, checked paths and new verification. Existing owning evidence remains
the source for functional behavior:

- [Header qualification](evidence/header-integration.json), including the exact
  independent reviews, real SDK/S3 journey, unchanged prior SES jobs and no sends.
- [Provider qualification](evidence/provider-integration.json), including actual
  isolated SES receiving/sending, private storage and delivery outcomes.
- [MIME](evidence/mime-integration.json), [copy](evidence/copy-integration.json) and
  [parse](evidence/parse-integration.json) qualification and their original failures.

## Verification and remaining scope

A fresh offline frozen-lockfile install in the integration checkout reused all
439 packages without downloading dependencies. The assembled workspace passed
`pnpm check`, all 48 SDK tests, and the independent Auth build and all eight Auth
tests. These checks establish the assembled source/build boundary; they do not
claim a new browser, provider or native-client run. Unchanged runtime/dependency
trees allow the existing explicitly attributed behavioral evidence to be reused.
The integration receives an assigned independent source/ancestry review before
merge; its exact head and review are recorded on the integration PR.

Screenshot publication remains incomplete. The maintainer explicitly deferred it
and UI work for this phase, so it does not block this platform integration. Earlier
evidence files preserve the historical draft gate and are not rewritten as if
images had been published. New visual work needs its applicable qualification.

No dev service restart, database migration, mail send, grant change, cloud mutation,
customer migration or production deployment is part of this integration. There
are no repository deployment workflows in the integrated tree. Full standard JMAP,
external JMAP-client authentication/qualification, native PostgreSQL protocol parity,
general domain onboarding, billing and production recovery/scale gates remain open
in the [engine matrix](engine/jmap-completeness.md) and
[rollout status](engine/rollout-status.md).
