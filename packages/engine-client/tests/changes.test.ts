import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { requestCapabilities } from "../src/capabilities";
import { EngineError, type MailboxChanges, type MailChanges } from "../src/index";
import { createMailClient } from "../src/mail";
import type { Call } from "../src/method";
import { JMAP_CORE, JMAP_MAIL, JMAP_PREVIEW, type JmapSession, type Json } from "../src/types";

const actor = {
  tenantId: randomUUID(),
  authIssuer: "https://auth.example.invalid",
  authSubject: "alice",
};
const accountId = randomUUID(),
  first = randomUUID(),
  second = randomUUID();
const session = {} as JmapSession;
const failure = (code: string, status?: number) => new EngineError(code, status);
const methods = [
  ["messageChanges", "Email/changes"],
  ["mailboxChanges", "Mailbox/changes"],
  ["threadChanges", "Thread/changes"],
] as const;
function body(patch: Record<string, Json> = {}): Record<string, Json> {
  return {
    accountId,
    oldState: "opaque:old",
    newState: "opaque:new",
    hasMoreChanges: false,
    created: [],
    updated: [],
    destroyed: [],
    updatedProperties: null,
    ...patch,
  };
}
function client(
  name: string,
  value: Record<string, Json>,
  observe: (calls: Parameters<Call>[2]) => void = () => {},
) {
  return createMailClient(async (receivedActor, receivedSession, calls) => {
    assert.equal(receivedActor, actor);
    assert.equal(receivedSession, session);
    observe(calls);
    return { sessionState: "session", methodResponses: [[name, value, "request"]] };
  }, failure);
}
const invalid = (error: unknown) =>
  error instanceof EngineError && error.code === "invalidResponse";

test("existing three changes methods send explicit bounded defaults and preserve opaque cursors", async () => {
  for (const [helper, name] of methods) {
    let attempts = 0;
    const cursor = "é".repeat(1024);
    const result = await client(name, body({ oldState: cursor }), (calls) => {
      attempts++;
      assert.deepEqual(calls, [
        [name, { accountId, sinceState: cursor, maxChanges: 1000 }, "request"],
      ]);
    })[helper](actor, session, accountId, cursor);
    assert.equal(result.oldState, cursor);
    assert.equal(attempts, 1);
  }
});

test("changes preflight rejects noncanonical accounts, oversized UTF8 states and invalid typed limits without transport", async () => {
  let attempts = 0;
  const unused = createMailClient(async () => {
    attempts++;
    throw Error("Unexpected transport");
  }, failure);
  for (const [helper] of methods) {
    for (const target of [accountId.toUpperCase(), accountId.replaceAll("-", ""), "other"])
      await assert.rejects(unused[helper](actor, session, target, "state"));
    await assert.rejects(unused[helper](actor, session, accountId, "é".repeat(1025)));
    for (const limit of [
      0,
      -0,
      -1,
      0.5,
      1001,
      Number.MAX_SAFE_INTEGER,
      Infinity,
      NaN,
      null,
      "1",
      true,
    ])
      await assert.rejects(unused[helper](actor, session, accountId, "state", limit as number));
  }
  assert.equal(attempts, 0);
});

test("RFC lifecycle overlaps and returned order survive, with every entry counted against requested limit", async () => {
  const values = { created: [second, first], updated: [first], destroyed: [second, first] };
  for (const [helper, name] of methods) {
    const result: MailChanges = await client(name, body(values))[helper](
      actor,
      session,
      accountId,
      "opaque:old",
      5,
    );
    assert.deepEqual(result.created, values.created);
    assert.deepEqual(result.updated, values.updated);
    assert.deepEqual(result.destroyed, values.destroyed);
    await assert.rejects(
      client(name, body(values))[helper](actor, session, accountId, "opaque:old", 4),
      invalid,
    );
  }
});

test("stable empty final and advancing empty continuing pages are valid without invented deltas", async () => {
  for (const [helper, name] of methods) {
    for (const fields of [
      { newState: "opaque:old", hasMoreChanges: false },
      { newState: "opaque:new", hasMoreChanges: false },
      { newState: "opaque:new", hasMoreChanges: true },
    ]) {
      const result = await client(name, body(fields))[helper](
        actor,
        session,
        accountId,
        "opaque:old",
        1,
      );
      assert.equal(result.newState, fields.newState);
      assert.equal(result.hasMoreChanges, fields.hasMoreChanges);
      assert.deepEqual([result.created, result.updated, result.destroyed], [[], [], []]);
    }
  }
});

test("changes reject wrong account or cursor, stalled progress, malformed lists and duplicate native entries", async () => {
  const patches: Record<string, Json>[] = [
    { accountId: randomUUID() },
    { accountId: accountId.toUpperCase() },
    { oldState: "other" },
    { newState: "opaque:old", hasMoreChanges: true },
    ...["created", "updated", "destroyed"].flatMap((key) => [
      { [key]: [first], newState: "opaque:old" },
      { [key]: [first, first] },
      { [key]: [first.toUpperCase()] },
      { [key]: null },
      { [key]: [1] },
    ]),
    { newState: "é".repeat(1025) },
    { oldState: "é".repeat(1025) },
    { hasMoreChanges: "false" },
  ];
  for (const [helper, name] of methods) {
    for (const patch of patches)
      await assert.rejects(
        client(name, body(patch))[helper](actor, session, accountId, "opaque:old"),
        invalid,
      );
    const missing = body();
    delete missing.destroyed;
    await assert.rejects(
      client(name, missing)[helper](actor, session, accountId, "opaque:old"),
      invalid,
    );
  }
});

test("changes accepts exactly 1000 entries and rejects excess without truncating a successful response", async () => {
  const selected = Array.from({ length: 1000 }, () => randomUUID());
  for (const [helper, name] of methods) {
    assert.deepEqual(
      (
        await client(name, body({ updated: selected }))[helper](
          actor,
          session,
          accountId,
          "opaque:old",
        )
      ).updated,
      selected,
    );
    await assert.rejects(
      client(name, body({ updated: selected, created: [first] }))[helper](
        actor,
        session,
        accountId,
        "opaque:old",
      ),
      invalid,
    );
    await assert.rejects(
      client(name, body({ updated: [...selected, first] }))[helper](
        actor,
        session,
        accountId,
        "opaque:old",
      ),
      invalid,
    );
  }
});

test("Mailbox-specific metadata is required and preserved, ordinary changes do not invent it", async () => {
  for (const updatedProperties of [
    null,
    [],
    ["unreadThreads", "totalEmails", "unreadEmails", "totalThreads"],
  ]) {
    const result: MailboxChanges = await client(
      "Mailbox/changes",
      body({ updatedProperties }),
    ).mailboxChanges(actor, session, accountId, "opaque:old");
    assert.deepEqual(result.updatedProperties, updatedProperties);
  }
  for (const updatedProperties of [["name"], ["totalEmails", "totalEmails"], [1], "totalEmails"]) {
    await assert.rejects(
      client("Mailbox/changes", body({ updatedProperties })).mailboxChanges(
        actor,
        session,
        accountId,
        "opaque:old",
      ),
      invalid,
    );
  }
  const missing = body();
  delete missing.updatedProperties;
  await assert.rejects(
    client("Mailbox/changes", missing).mailboxChanges(actor, session, accountId, "opaque:old"),
    invalid,
  );
  for (const [helper, name] of [methods[0], methods[2]]) {
    const result = await client(name, body())[helper](actor, session, accountId, "opaque:old");
    assert(!Object.hasOwn(result, "updatedProperties"));
  }
});

test("resync, current access and finite server failures remain explicit and are never retried", async () => {
  for (const [helper] of methods) {
    for (const [type, expected, status] of [
      ["cannotCalculateChanges", "cannotCalculateChanges", 400],
      ["forbidden", "forbidden", 400],
      ["accountNotFound", "accountNotFound", 400],
      ["serverFail", "unavailable", 503],
    ] as const) {
      let attempts = 0;
      await assert.rejects(
        client("error", { type, description: "PRIVATE" }, () => {
          attempts++;
        })[helper](actor, session, accountId, "opaque:old"),
        (error) =>
          error instanceof EngineError &&
          error.code === expected &&
          error.status === status &&
          !error.message.includes("PRIVATE"),
      );
      assert.equal(attempts, 1);
    }
  }
});

test("changes reuse method and call-ID binding without accepting another operation's result", async () => {
  for (const [helper, name] of methods) {
    await assert.rejects(
      client("Other/changes", body())[helper](actor, session, accountId, "opaque:old"),
      invalid,
    );
    const wrongId = createMailClient(
      async () => ({ sessionState: "session", methodResponses: [[name, body(), "other"]] }),
      failure,
    );
    await assert.rejects(wrongId[helper](actor, session, accountId, "opaque:old"), invalid);
  }
});

test("existing preview advertisement and standard Mail negotiation cover changes without a new feature gate", () => {
  const calls = methods.map(
    ([, name]) => [name, { accountId, sinceState: "old", maxChanges: 1000 }, name] as const,
  );
  for (const standard of [false, true]) {
    const capability = standard ? JMAP_MAIL : JMAP_PREVIEW;
    const discovered = {
      capabilities: {
        [JMAP_CORE]: {},
        [capability]: standard ? {} : { supportedMethods: methods.map(([, name]) => name) },
      },
    } as unknown as JmapSession;
    assert.deepEqual(
      requestCapabilities(
        discovered,
        calls.map(([name, args, callId]) => [name, args, callId]),
        () => Error("unsupportedCapability"),
      ),
      [JMAP_CORE, capability],
    );
  }
});
