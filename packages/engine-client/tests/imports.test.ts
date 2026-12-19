import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError, type ImportMessagesInput } from "../src/index";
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
  folder = randomUUID(),
  emailId = randomUUID(),
  threadId = randomUUID();
const failure = (code: string, status?: number) => new EngineError(code, status);
const item = () => ({ blobId: "opaque_upload", mailboxIds: { [folder]: true as const } });
const made = (id = emailId) => ({ id, blobId: "opaque_canonical", threadId, size: 42 });
function body(fields: Record<string, Json> = {}): Record<string, Json> {
  return {
    accountId,
    oldState: "before",
    newState: "after",
    created: null,
    notCreated: null,
    ...fields,
  };
}
function client(
  value: Record<string, Json>,
  observe: (calls: Parameters<Call>[2]) => void = () => {},
  name = "Email/import",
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

test("import preserves frozen inputs, wire dates/guard spelling and valid partial results", async () => {
  const key = "x".repeat(255),
    blobId = "b".repeat(255),
    receivedAt = "2026-12-19T01:00:00.000000000000+02:00";
  const good = Object.freeze({
    blobId,
    mailboxIds: Object.freeze({ [folder]: true as const }),
    keywords: Object.freeze({ "custom/a~b": true as const }),
    receivedAt,
  });
  const input = Object.freeze({ [key]: good, bad: Object.freeze(item()) });
  const saved = structuredClone(input),
    guard = "opaque-old-spelling";
  let attempts = 0;
  const result = await client(
    body({
      created: { [key]: made() },
      notCreated: {
        bad: { type: "invalidProperties", properties: ["blobId"], description: "PRIVATE" },
      },
    }),
    (calls) => {
      attempts++;
      assert.deepEqual(calls, [
        ["Email/import", { accountId, emails: input, ifInState: guard }, "request"],
      ]);
    },
  ).importMessages(actor, session, accountId, input, guard);
  assert.deepEqual(input, saved);
  assert.equal(result.created?.[key]?.id, emailId);
  assert.deepEqual(result.notCreated?.bad, { type: "invalidProperties", properties: ["blobId"] });
  assert(!JSON.stringify(result).includes("PRIVATE"));
  assert.equal(attempts, 1);
  // Returned oldState is canonical server state, not an echo of a write guard.
  assert.notEqual(result.oldState, guard);
});

test("import preflight bounds keys/items/maps/states before transport without normalization", async () => {
  let attempts = 0;
  const unused = createMailClient(async () => {
    attempts++;
    throw Error("Unexpected transport");
  }, failure);
  const inputs = [
    null,
    [],
    { "bad key": item() },
    { ["k".repeat(256)]: item() },
    Object.fromEntries(Array.from({ length: 101 }, (_, n) => [String(n), item()])),
    { a: { ...item(), mailboxIds: {} } },
    { a: { ...item(), mailboxIds: { [folder.toUpperCase()]: true } } },
    { a: { ...item(), mailboxIds: { "#folder": true } } },
    { a: { ...item(), mailboxIds: { [folder]: false } } },
    { a: { ...item(), keywords: { bad: false } } },
    { a: { ...item(), keywords: { "bad key": true } } },
    {
      a: {
        ...item(),
        keywords: Object.fromEntries(Array.from({ length: 65 }, (_, n) => [String(n), true])),
      },
    },
    { a: { ...item(), keywords: { ["k".repeat(129)]: true } } },
    { a: { ...item(), receivedAt: null } },
    { a: { ...item(), extra: true } },
    { a: { ...item(), blobId: "bad/id" } },
  ];
  for (const values of inputs)
    await assert.rejects(
      unused.importMessages(actor, session, accountId, values as ImportMessagesInput),
    );
  await assert.rejects(
    unused.importMessages(actor, session, accountId.toUpperCase(), { a: item() }),
  );
  await assert.rejects(
    unused.importMessages(actor, session, accountId, { a: item() }, "é".repeat(1025)),
  );
  assert.equal(attempts, 0);
});

test("import accepts exact microseconds and compatible offsets/zero/long fractions without rewriting them", async () => {
  for (const receivedAt of [
    "0000-01-01T00:00:00Z",
    "9999-12-31T23:59:59.999999Z",
    "1969-12-31T23:59:59.999999Z",
    "2026-12-19T01:00:00+02:00",
    "2026-12-19T01:00:00.0Z",
    "2026-12-19T01:00:00.123456000000Z",
    `2026-12-19T01:00:00.000001${"0".repeat(2000)}+02:00`,
  ]) {
    const values = { a: { ...item(), receivedAt } };
    await client(body({ created: { a: made() } }), (calls) =>
      assert.deepEqual(calls[0]?.[1].emails, values),
    ).importMessages(actor, session, accountId, values);
  }
});

test("import rejects discarded fractional digits, leap seconds and normalized year overflow before transport", async () => {
  let attempts = 0;
  const unused = createMailClient(async () => {
    attempts++;
    throw Error("Unexpected transport");
  }, failure);
  for (const receivedAt of [
    "2026-12-19T01:00:00.1234567Z",
    "2026-12-19T01:00:00.1234560001Z",
    "2026-12-19T01:00:00.0000000001Z",
    "2016-12-31T23:59:60Z",
    "+002026-12-19T01:00:00Z",
    "0000-01-01T00:00:00+00:01",
    "9999-12-31T23:59:59-00:01",
    "2026-02-30T00:00:00Z",
  ])
    await assert.rejects(
      unused.importMessages(actor, session, accountId, { a: { ...item(), receivedAt } }),
    );
  assert.equal(attempts, 0);
});

test("import requires complete disjoint outcome keys and distinct logical IDs, while blobs/threads may repeat", async () => {
  const input = { a: item(), b: item() };
  const second = made(randomUUID());
  const result = await client(body({ created: { a: made(), b: second } })).importMessages(
    actor,
    session,
    accountId,
    input,
  );
  assert.equal(result.created?.a?.blobId, result.created?.b?.blobId);
  assert.equal(result.created?.a?.threadId, result.created?.b?.threadId);
  const failures: Record<string, Json>[] = [
    { created: { a: made() } },
    { created: { a: made(), b: second, foreign: made(randomUUID()) } },
    { created: { a: made(), b: second }, notCreated: { a: { type: "invalidEmail" } } },
    { created: { a: made(), b: made() } },
    { created: null, notCreated: null },
    { created: { a: { ...made(), id: emailId.toUpperCase() }, b: second } },
    { created: { a: { ...made(), threadId: "other" }, b: second } },
    { created: { a: { ...made(), size: -1 }, b: second } },
    { accountId: randomUUID(), created: { a: made(), b: second } },
  ];
  for (const fields of failures)
    await assert.rejects(
      client(body(fields)).importMessages(actor, session, accountId, input),
      invalid,
    );
});

test("empty/all-failed imports preserve null maps/state and legacy finite errors without invented descriptors", async () => {
  const empty = await client(body({ newState: "before" }), (calls) =>
    assert.deepEqual(calls[0]?.[1], { accountId, emails: {} }),
  ).importMessages(actor, session, accountId, {});
  assert.equal(empty.created, null);
  assert.equal(empty.notCreated, null);
  for (const type of ["invalidProperties", "invalidEmail", "tooLarge", "forbidden", "notFound"]) {
    const result = await client(
      body({
        newState: "before",
        notCreated: { a: { type, description: "PRIVATE", properties: ["mailboxIds", "blobId"] } },
      }),
    ).importMessages(actor, session, accountId, { a: item() });
    assert.deepEqual(result.notCreated?.a, { type, properties: ["mailboxIds", "blobId"] });
  }
  const unknownOld = await client(
    body({ oldState: null, notCreated: { a: { type: "invalidEmail" } } }),
  ).importMessages(actor, session, accountId, { a: item() });
  assert.equal(unknownOld.oldState, null);
});

test("import rejects inconsistent progress, missing fields and unsafe per-item shapes", async () => {
  const patches: Record<string, Json>[] = [
    { newState: "before", created: { a: made() } },
    { notCreated: { a: { type: "invalidEmail" } } },
    { newState: "before", notCreated: { a: { type: "PRIVATE_UNSAFE_CODE" } } },
    ...[["subject"], ["blobId", "blobId"], [true]].map((properties) => ({
      newState: "before",
      notCreated: { a: { type: "invalidProperties", properties } },
    })),
    { oldState: "é".repeat(1025), created: { a: made() } },
    { newState: "é".repeat(1025), created: { a: made() } },
    { created: { a: { ...made(), blobId: "bad/id" } } },
  ];
  for (const patch of patches)
    await assert.rejects(
      client(body(patch)).importMessages(actor, session, accountId, { a: item() }),
      invalid,
    );
  const missing = body({ created: { a: made() } });
  delete missing.notCreated;
  await assert.rejects(
    client(missing).importMessages(actor, session, accountId, { a: item() }),
    invalid,
  );
});

test("import accepts100 independent outcomes and rejects101 input entries without hidden splitting", async () => {
  const input = Object.fromEntries(Array.from({ length: 100 }, (_, n) => [String(n), item()]));
  const created = Object.fromEntries(Object.keys(input).map((key) => [key, made(randomUUID())]));
  let attempts = 0;
  const result = await client(body({ created }), () => {
    attempts++;
  }).importMessages(actor, session, accountId, input);
  assert.equal(Object.keys(result.created ?? {}).length, 100);
  assert.equal(attempts, 1);
});

test("method/call binding and finite import failures never replay an uncertain write", async () => {
  for (const [type, expected, status] of [
    ["stateMismatch", "stateMismatch", 400],
    ["accountNotFound", "accountNotFound", 400],
    ["requestTooLarge", "requestTooLarge", 400],
    ["serverFail", "unavailable", 503],
  ] as const) {
    let attempts = 0;
    await assert.rejects(
      client(
        { type, description: "PRIVATE" },
        () => {
          attempts++;
        },
        "error",
      ).importMessages(actor, session, accountId, { a: item() }),
      (error) =>
        error instanceof EngineError &&
        error.code === expected &&
        error.status === status &&
        !error.message.includes("PRIVATE"),
    );
    assert.equal(attempts, 1);
  }
  await assert.rejects(
    client(body({ created: { a: made() } }), () => {}, "Email/set").importMessages(
      actor,
      session,
      accountId,
      { a: item() },
    ),
    invalid,
  );
  let attempts = 0;
  const uncertain = createMailClient(async () => {
    attempts++;
    throw new EngineError("unavailable", 503);
  }, failure);
  await assert.rejects(
    uncertain.importMessages(actor, session, accountId, { a: item() }),
    /unavailable/,
  );
  assert.equal(attempts, 1);
});
