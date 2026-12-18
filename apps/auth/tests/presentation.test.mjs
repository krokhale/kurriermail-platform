import assert from "node:assert/strict";
import { mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { LOCALE_LABELS } from "@kurrier/ui/locales";
import { catalogs } from "../dist/i18n.js";
import { loadPresentation, PresentationSchema } from "../dist/ui/config.js";
import { renderPage } from "../dist/ui/screens.js";

test("presentation accepts only data and finite shared appearance choices", () => {
  const profile = loadPresentation(true, "");
  for (const extra of [
    { layout: "injected" },
    { theme: "custom" },
    { mode: "auto" },
    { defaultLocale: "xx" },
    { css: "body{}" },
    { secret: "private" },
  ]) {
    assert.equal(PresentationSchema.safeParse({ ...profile, ...extra }).success, false);
  }
  for (const home of [
    "javascript:alert(1)",
    "https://user:password@example.invalid",
    "https://example.invalid/#script",
    "http://remote.example.invalid",
  ]) {
    assert.equal(
      PresentationSchema.safeParse({
        ...profile,
        links: { ...profile.links, home },
      }).success,
      false,
    );
  }
});
test("operator override validates before use and diagnostics omit supplied values", () => {
  const dir = mkdtempSync(join(tmpdir(), "kurrier-auth-ui-"));
  try {
    const path = join(dir, "presentation.json"),
      profile = loadPresentation(true, "");
    const value = {
      ...profile,
      brand: { ...profile.brand, name: "Example Brand" },
      theme: "teal",
      defaultLocale: "de",
    };
    writeFileSync(path, JSON.stringify(value));
    assert.equal(loadPresentation(false, path).brand.name, "Example Brand");
    writeFileSync(
      path,
      JSON.stringify({
        ...value,
        links: { ...value.links, home: "http://127.0.0.1:1234/" },
      }),
    );
    assert.equal(loadPresentation(true, path).theme, "teal");
    assert.throws(() => loadPresentation(false, path), /requires HTTPS/);
    writeFileSync(path, JSON.stringify({ ...value, secret: "DO_NOT_ECHO" }));
    assert.throws(
      () => loadPresentation(true, path),
      (error) => error.message.includes("fields") && !error.message.includes("DO_NOT_ECHO"),
    );
    const alias = join(dir, "alias.json");
    symlinkSync(path, alias);
    assert.throws(() => loadPresentation(true, alias), /Invalid Auth presentation file/);
    assert.throws(() => loadPresentation(true, "relative.json"), /absolute/);
    writeFileSync(path, " ".repeat(65537));
    assert.throws(() => loadPresentation(true, path), /Invalid Auth presentation file/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
test("SSR escapes configured text and preserves reset proof only on same-screen language links", () => {
  const presentation = loadPresentation(true, "");
  presentation.brand.name = "<img src=x onerror=alert(1)>";
  const html = renderPage({
    presentation,
    language: "en",
    theme: "indigo",
    mode: "system",
    title: "reset",
    path: "/reset-password",
    query: "",
    forms: [
      {
        action: "/reset-password",
        csrf: "synthetic",
        query: "",
        submit: "Reset",
        fields: [],
        hidden: { token: "synthetic-proof" },
      },
    ],
  });
  assert.ok(!html.includes("<img src=x"));
  assert.ok(html.includes("&lt;img"));
  assert.ok(html.includes("/reset-password?lang=de&amp;token=synthetic-proof"));
  assert.ok(!html.includes("/sign-in?lang=en&amp;token="));
  assert.ok(!html.includes("<style"));
});

test("Auth catalogs match the shared Mail locale inventory and message contract", () => {
  assert.deepEqual(Object.keys(catalogs).sort(), Object.keys(LOCALE_LABELS).sort());
  const expected = Object.keys(catalogs.en).sort();
  for (const messages of Object.values(catalogs))
    assert.deepEqual(Object.keys(messages).sort(), expected);
});
