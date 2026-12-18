# UI conventions

The selected stack is Next.js, shadcn, Mantine and released Beta Lab UI behind
`@kurrier/ui`. The old Kurrier interface guides features and visual hierarchy.
Official shadcn components are installed through its CLI; existing Beta Lab
primitives are reused rather than duplicated.

## Reuse first

Before adding UI, inspect the selected project's public component exports,
catalogue, comparable screens and Beta Lab primitives. Prefer reuse, composition
or a supported variant. Create/replace a component for a concrete accessibility,
interaction, responsive or maintainability benefit and explain the gap in the PR.
An absent catalogue entry alone does not prove there is no reusable component.

Keep generic primitives behind a project UI facade and business behavior in the
owning feature. Promote upstream only when extraction is selected. Do not force
a generic abstraction for a single-use feature component. Keep the public
catalogue/examples current when components are introduced or retired.

## Reusable sizing

Shared size/variant props and theme tokens own repeatable spacing, typography,
colors, radii and validation appearance. Local classes handle actual layout and
responsive/accessibility requirements. Inspect partial-prop default inheritance
before removing overrides; retain deliberate variants and controlled values.

Keep semantic HTML and Tailwind for presentation. When Mantine is selected, use
its interactive controls without introducing presentation wrapper trees. Reuse
the agreed form and action abstractions when available. Verify keyboard/focus,
loading/empty/error states, drafts, narrow layouts and light/dark themes through
the actual interface; mocks do not establish working functionality.
