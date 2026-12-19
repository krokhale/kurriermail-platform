import assert from "node:assert/strict";
import test from "node:test";
import { logoutConfirmationPolicy } from "../dist/logout.js";

test("logout form redirects permit only the exact active client's registered callback origin", () => {
  const registered = ["https://mail.example.invalid/api/auth/signed-out"];
  const policy = logoutConfirmationPolicy(registered[0], registered);
  assert(policy.includes("form-action 'self' https://mail.example.invalid;"));
  for (const redirect of [
    null,
    "https://foreign.example.invalid/",
    `${registered[0]}?extra=1`,
    "https://mail.example.invalid/other",
  ]) {
    const denied = logoutConfirmationPolicy(redirect, registered);
    assert(denied.includes("form-action 'self';"));
    assert(!denied.includes("https:"));
  }
  assert(logoutConfirmationPolicy(registered[0], []).includes("form-action 'self';"));
});
