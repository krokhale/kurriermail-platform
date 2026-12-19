import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError } from "../src/index";
import type { MessageQuery } from "../src/mail";
import { createMailClient } from "../src/mail";
import type { Call } from "../src/method";
import type { JmapSession, Json } from "../src/types";

const actor = {
  tenantId: randomUUID(),
  authIssuer: "https://auth.example.invalid",
  authSubject: "alice",
};
const session = {} as JmapSession;
const accountId = randomUUID(),
  emailId = randomUUID();
const failure = (code: string, status?: number) => new EngineError(code, status);

test("bounded query inputs reject excessive trees, unsupported body search and incomplete keyword comparators before transport", async () => {
  let attempts = 0;
  const client = createMailClient(async () => {
    attempts++;
    throw Error("Unexpected transport");
  }, failure);
  let deep: unknown = {};
  for (let i = 0; i < 9; i++) deep = { operator: "AND", conditions: [deep] };
  for (const input of [
    { filter: deep },
    { filter: { operator: "OR", conditions: Array.from({ length: 64 }, () => ({})) } },
    { filter: { body: "unsupported" } },
    { filter: { subject: "é".repeat(513) } },
    { sort: [{ property: "hasKeyword" }] },
  ])
    await assert.rejects(client.queryMessages(actor, session, accountId, input as MessageQuery));
  assert.equal(attempts, 0);
});

test("typed mail writes preserve state guards and reject per-item failures without replay or private diagnostics", async () => {
  let attempts = 0;
  const call: Call = async (receivedActor, receivedSession, calls) => {
    attempts++;
    assert.equal(receivedActor, actor);
    assert.equal(receivedSession, session);
    assert.deepEqual(calls[0]?.slice(0, 2), [
      "Email/set",
      {
        accountId,
        ifInState: "initial",
        update: { [emailId]: { "keywords/$seen": null } },
        destroy: [],
      },
    ]);
    return {
      sessionState: "session",
      methodResponses: [
        [
          "Email/set",
          {
            accountId,
            oldState: "initial",
            newState: "initial",
            updated: null,
            notUpdated: { [emailId]: { type: "forbidden", description: "PRIVATE MESSAGE" } },
            destroyed: null,
            notDestroyed: null,
          },
          "request",
        ],
      ],
    };
  };
  await assert.rejects(
    createMailClient(call, failure).updateMessage(
      actor,
      session,
      accountId,
      emailId,
      { "keywords/$seen": null },
      "initial",
    ),
    (error) =>
      error instanceof EngineError &&
      error.code === "forbidden" &&
      !error.message.includes("PRIVATE"),
  );
  assert.equal(attempts, 1);
});

test("read helpers preserve explicit full-resync errors, enforce account response binding and reject malformed success", async () => {
  const cases: [string, Record<string, Json>, string, number][] = [
    [
      "error",
      { type: "cannotCalculateChanges", description: "PRIVATE CURSOR" },
      "cannotCalculateChanges",
      400,
    ],
    ["error", { type: "serverFail", description: "PRIVATE DATABASE" }, "unavailable", 503],
    ["error", { type: "invalidData", description: "PRIVATE MIME" }, "invalidData", 400],
    [
      "Email/changes",
      {
        accountId: randomUUID(),
        oldState: "old",
        newState: "new",
        hasMoreChanges: false,
        created: [],
        updated: [],
        destroyed: [],
      },
      "invalidResponse",
      0,
    ],
    ["Email/changes", { accountId, created: [] }, "invalidResponse", 0],
  ];
  for (const [name, body, code, status] of cases) {
    const client = createMailClient(
      async () => ({ sessionState: "session", methodResponses: [[name, body, "request"]] }),
      failure,
    );
    await assert.rejects(
      client.messageChanges(actor, session, accountId, "old"),
      (error) =>
        error instanceof EngineError &&
        error.code === code &&
        error.status === status &&
        !error.message.includes("PRIVATE"),
    );
  }
});

test("partial import results retain successful IDs and failed items without exposing server descriptions", async () => {
  const threadId = randomUUID();
  const client = createMailClient(
    async () => ({
      sessionState: "session",
      methodResponses: [
        [
          "Email/import",
          {
            accountId,
            oldState: "old",
            newState: "new",
            created: { ok: { id: emailId, blobId: "blob", threadId, size: 20 } },
            notCreated: { bad: { type: "notFound", description: "PRIVATE BLOB" } },
          },
          "request",
        ],
      ],
    }),
    failure,
  );
  const result = await client.importMessages(actor, session, accountId, {
    ok: { blobId: "upload", mailboxIds: { [randomUUID()]: true } },
    bad: { blobId: "missing", mailboxIds: { [randomUUID()]: true } },
  });
  assert.equal(result.created?.ok?.id, emailId);
  assert.deepEqual(result.notCreated?.bad, { type: "notFound" });
  assert(!JSON.stringify(result).includes("PRIVATE"));
});
