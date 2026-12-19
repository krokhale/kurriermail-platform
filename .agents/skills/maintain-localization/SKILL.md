---
name: maintain-localization
description: Maintain Kurriermail dictionaries, terminology, interpolation and locale presentation for localized features or audits. Preserve server-loaded typed dictionaries and the selected locale inventory.
---

# Maintain localization

Follow [root policy](../../../AGENTS.md#localization). Inspect the current locale
inventory, dictionary owners/types, server loaders and affected callers first.
The web initially selects English; independent Auth retains its existing inventory.
Do not copy BCDF's locale list or expand supported languages without selected scope.

Keep matching nested keys, value shapes and interpolation placeholders across
supported locales. Include validation, success/toasts, empty states and accessibility
alongside visible text. Use existing navigation/title/preferences key organization
once established; avoid unrelated key renames or translation rewrites.

Load dictionaries on the server and pass only needed typed sections to clients.
Do not embed dictionaries in components or ship every locale for client selection.
Translate complete messages where grammar requires it. Preserve placeholders,
formatting tokens, technical IDs and customer-authored mail. Reuse established mail,
account and billing terminology; raise ambiguity rather than changing permissions,
pricing or supported capabilities through translation.

Keep language, timezone, country and billing currency distinct. Use agreed formatting
and locale fonts; verify glyphs, long text, wrapping, keyboard/focus and narrow/theme
layouts when affected. Never infer billing currency from interface language.

Parse changed dictionaries and compare leaf keys/types/interpolation. Check callers
for hardcoded copy, raw keys, missing fallback or exposed server/provider details.
Use actual owning type/lint checks through [verify-changes](../verify-changes/SKILL.md).
Exercise affected locales when rendering/interaction warrants it. Use fictional data;
report coverage and uncertain terminology without claiming linguistic review from
technical key parity alone.
