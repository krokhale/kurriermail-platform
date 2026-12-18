# Project UI facade

Follows BCDF's explicit Beta Lab/shadcn/Mantine entry points. Generic controls/forms
come from released `@betalab/ui`; project shells/branding and intentional additions
live here. Auth retains its existing locale/theme validation and logo asset.

Use `@kurrier/ui` for shadcn primitives, `/mantine` for approved interactive controls,
`/forms` for server-safe decoding/results and `/provider` for Beta Lab providers.
Shared CSS lives at `/styles.css`; hosts own their global theme and runtime.
See [reuse and sizing conventions](../../docs/ui.md).

Install missing official shadcn components with the configured base-nova CLI before
editing them. Keep a catalogue as additions are introduced. `pnpm --filter @kurrier/ui
build` emits the Node-compatible facade used by the independent Auth service.
