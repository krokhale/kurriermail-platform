import assert from "node:assert/strict";
import test from "node:test";
import { loadConfig } from "../dist/config.js";

const base = {
  NODE_ENV: "production",
  AUTH_DATABASE_URL: "postgresql://runtime:synthetic@127.0.0.1:5432/auth_config",
  AUTH_DATABASE_NAME: "auth_config",
  AUTH_ISSUER: "https://auth.example.invalid",
  AUTH_SECRET: "a".repeat(64),
};
const smtp = {
  AUTH_SMTP_HOST: "smtp.example.invalid",
  AUTH_SMTP_USERNAME: "synthetic",
  AUTH_SMTP_PASSWORD: "PRIVATE_SMTP_PASSWORD",
  AUTH_SMTP_FROM: "auth@example.invalid",
};
test("SMTP configuration is complete, encrypted and secret-safe", () => {
  assert.equal(loadConfig({ ...base, ...smtp }).smtp.AUTH_SMTP_PORT, 587);
  assert.equal(loadConfig({ ...base, ...smtp, AUTH_SMTP_PORT: "465" }).smtp.AUTH_SMTP_PORT, 465);
  for (const bad of [
    { ...smtp, AUTH_SMTP_PASSWORD: undefined },
    { ...smtp, AUTH_SMTP_PORT: "0" },
    { ...smtp, AUTH_SMTP_HOST: "smtp.invalid/path" },
    {
      ...smtp,
      AUTH_SMTP_FROM: "x@example.invalid\r\nBcc:other@example.invalid",
    },
  ]) {
    assert.throws(
      () => loadConfig({ ...base, ...bad }),
      (e) => e.message.includes("SMTP") && !e.message.includes("PRIVATE_SMTP_PASSWORD"),
    );
  }
});
test("isolated capture cannot activate an SMTP transport", () => {
  assert.throws(
    () =>
      loadConfig({
        ...base,
        ...smtp,
        NODE_ENV: "test",
        AUTH_TEST_MODE: "true",
        AUTH_HOST: "127.0.0.1",
        AUTH_ISSUER: "http://127.0.0.1:4100",
      }),
    /capture/,
  );
});
