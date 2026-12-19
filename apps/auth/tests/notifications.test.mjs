import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";
import { promisify } from "node:util";
import { smtpFixture } from "./smtp-fixture.mjs";

test("SMTP requires trusted TLS/authentication and acceptance; errors never expose transport secrets", async () => {
  const directory = await mkdtemp(join(tmpdir(), "kurrier-auth-smtp-"));
  let smtp;
  try {
    const key = join(directory, "key.pem"),
      cert = join(directory, "cert.pem"),
      failure = join(directory, "failure");
    await promisify(execFile)("openssl", [
      "req",
      "-x509",
      "-newkey",
      "rsa:2048",
      "-nodes",
      "-subj",
      "/CN=Owned SMTP fixture",
      "-addext",
      "subjectAltName=IP:127.0.0.1",
      "-days",
      "1",
      "-keyout",
      key,
      "-out",
      cert,
    ]);
    smtp = await smtpFixture({
      key: await readFile(key),
      cert: await readFile(cert),
      username: "synthetic-sender",
      password: "PRIVATE_SYNTHETIC_SMTP_PASSWORD",
      failure,
    });
    const send = async ({ trusted = true, password = "PRIVATE_SYNTHETIC_SMTP_PASSWORD" } = {}) => {
      const child = spawn(process.execPath, ["--input-type=module"], {
        cwd: resolve("."),
        env: {
          PATH: process.env.PATH,
          NODE_EXTRA_CA_CERTS: trusted ? cert : undefined,
          NODE_OPTIONS: `--require=${resolve("../../tests/deny-external.cjs")}`,
          KURRIER_E2E_PORTS: String(smtp.port),
        },
        stdio: ["pipe", "pipe", "pipe"],
      });
      let stdout = "",
        stderr = "";
      child.stdout.on("data", (b) => {
        stdout += b;
      });
      child.stderr.on("data", (b) => {
        stderr += b;
      });
      child.stdin.end(
        `import{notificationSender}from'./dist/notifications.js';import{loadConfig}from'./dist/config.js';try{const config=loadConfig(${JSON.stringify({ AUTH_DATABASE_URL: "postgresql://runtime:synthetic@127.0.0.1:5432/auth_test", AUTH_DATABASE_NAME: "auth_test", AUTH_ISSUER: "https://auth.example.invalid", AUTH_SECRET: "a".repeat(64), AUTH_SMTP_HOST: "127.0.0.1", AUTH_SMTP_PORT: String(smtp.port), AUTH_SMTP_USERNAME: "synthetic-sender", AUTH_SMTP_PASSWORD: password, AUTH_SMTP_FROM: "auth@example.invalid" })});const send=await notificationSender(config,'Example <brand>');await send({purpose:'verify-email',to:'synthetic@example.invalid',url:'https://auth.example.invalid/api/auth/verify-email?token=PRIVATE_SYNTHETIC_PROOF'},'de');console.log(JSON.stringify({ok:true}));}catch(e){console.log(JSON.stringify({ok:false,error:e.message}));}`,
      );
      await new Promise((resolve, reject) => {
        child.once("error", reject);
        child.once("close", (code) =>
          code === 0 ? resolve() : reject(Error("SMTP probe process failed")),
        );
      });
      assert(!stdout.includes("PRIVATE_SYNTHETIC"));
      assert(!stderr.includes("PRIVATE_SYNTHETIC"));
      return JSON.parse(stdout);
    };
    assert.equal((await send()).ok, true);
    assert.equal(smtp.messages.length, 1);
    assert.equal((await send({ trusted: false })).ok, false);
    assert.equal((await send({ password: "WRONG_PRIVATE_SYNTHETIC_PASSWORD" })).ok, false);
    await writeFile(failure, "reject-data", { mode: 0o600 });
    assert.equal((await send()).error, "Auth notification delivery failed");
    assert.equal(smtp.messages.length, 1);
  } finally {
    await smtp?.close();
    await rm(directory, { recursive: true, force: true });
  }
});
