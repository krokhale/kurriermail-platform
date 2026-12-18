import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError } from "../src/index";
import { createSubmissionClient } from "../src/submission";
import type { JmapSession, MethodCall } from "../src/types";
const actor = {
  tenantId: randomUUID(),
  authIssuer: "https://auth.example.invalid",
  authSubject: "synthetic",
};
const session = {} as JmapSession;
const input = {
  emailId: randomUUID(),
  identityId: randomUUID(),
  mutationId: randomUUID(),
  draftsId: randomUUID(),
  sentId: randomUUID(),
};
test("HTTP-success JMAP rejection is never accepted as sending; malformed/server failures remain uncertain", async () => {
  for (const [name, value, code, status] of [
    [
      "EmailSubmission/set",
      { notCreated: { item: { type: "invalidRecipients", description: "private details" } } },
      "invalidRecipients",
      400,
    ],
    ["EmailSubmission/set", { created: { item: { id: "malformed" } } }, "invalidResponse", 0],
    ["error", { type: "serverFail", description: "private details" }, "unavailable", 503],
  ] as const) {
    const client = createSubmissionClient(
      async () => ({
        methodResponses: [[name, value, "request"]] as MethodCall[],
        sessionState: "state",
      }),
      (code, status) => new EngineError(code, status),
    );
    await assert.rejects(
      client.submit(actor, session, randomUUID(), input),
      (error) =>
        error instanceof EngineError &&
        error.code === code &&
        error.status === status &&
        !error.message.includes("private"),
    );
  }
});
