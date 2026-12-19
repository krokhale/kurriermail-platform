import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError } from "../src/index";
import { createMailClient } from "../src/mail";
import {
  createMessageMutationClient,
  type MessageSetInput,
  messageKeywords,
  messageMailboxes,
} from "../src/messages";
import type { Call } from "../src/method";
import type { JmapSession, Json } from "../src/types";

const actor = {
  tenantId: randomUUID(),
  authIssuer: "https://auth.example.invalid",
  authSubject: "alice",
};
const session: JmapSession = {
  capabilities: {},
  accounts: {},
  primaryAccounts: {},
  username: "alice",
  state: "session",
  apiUrl: "https://engine.example.invalid/jmap",
  uploadUrl: "https://engine.example.invalid/upload/{accountId}",
  downloadUrl: "https://engine.example.invalid/download/{accountId}/{blobId}/{name}",
  eventSourceUrl: "https://engine.example.invalid/events",
};
const accountId = randomUUID(),
  first = randomUUID(),
  second = randomUUID(),
  missing = randomUUID(),
  folder = randomUUID();
const failure = (code: string, status?: number) => new EngineError(code, status);
function result(fields: Record<string, Json> = {}) {
  return {
    accountId,
    oldState: "before",
    newState: "after",
    updated: null,
    notUpdated: null,
    destroyed: null,
    notDestroyed: null,
    ...fields,
  };
}
function client(
  value: Record<string, Json>,
  observe: (calls: Parameters<Call>[2]) => void = () => {},
) {
  return createMessageMutationClient(async (_actor, _session, calls) => {
    observe(calls);
    return { sessionState: "session", methodResponses: [["Email/set", value, "request"]] };
  }, failure);
}

test("bulk message mutations preserve the guard, escaped keywords and partial success without private diagnostics", async () => {
  const values: MessageSetInput = {
    ifInState: "before",
    update: {
      [first]: { "keywords/foo~1bar~0baz": true, [`mailboxIds/${folder}`]: true },
      [second]: { keywords: {} },
    },
    destroy: [missing],
  };
  let attempts = 0;
  const outcome = await client(
    result({
      updated: { [first]: null },
      notUpdated: {
        [second]: { type: "invalidProperties", properties: ["keywords"], description: "PRIVATE" },
      },
      notDestroyed: { [missing]: { type: "notFound", description: "PRIVATE" } },
    }),
    (calls) => {
      attempts++;
      assert.deepEqual(calls, [["Email/set", { accountId, ...values }, "request"]]);
    },
  ).setMessages(actor, session, accountId, values);
  assert.deepEqual(outcome.updated, { [first]: null });
  assert.deepEqual(outcome.notUpdated, {
    [second]: { type: "invalidProperties", properties: ["keywords"] },
  });
  assert.deepEqual(outcome.notDestroyed, { [missing]: { type: "notFound" } });
  assert(!JSON.stringify(outcome).includes("PRIVATE"));
  assert.equal(attempts, 1);
});

test("bulk inputs reject unsupported paths, wrong value kinds, collisions and overlapping IDs before transport", async () => {
  let attempts = 0;
  const mutations = createMessageMutationClient(async () => {
    attempts++;
    throw Error("Unexpected call");
  }, failure);
  const patches = [
    { subject: "No content edits" },
    { keywords: true },
    { mailboxIds: null },
    { mailboxIds: {} },
    { keywords: { invalid: false } },
    { keywords: { "with space": true } },
    { keywords: { é: true } },
    { keywords: { "bad]": true } },
    { "keywords/": null },
    { "keywords/raw/slash": true },
    { "keywords/bad~2escape": true },
    { "keywords/foo": { bar: true } },
    { "keywords/foo": false },
    { "keywords/foo": null, keywords: {} },
    { [`mailboxIds/${folder}`]: true, mailboxIds: { [folder]: true } },
    { "mailboxIds/not-a-uuid": true },
    { [`mailboxIds/${folder}/nested`]: null },
    { keywords: Object.fromEntries(Array.from({ length: 65 }, (_, n) => [`k${n}`, true])) },
    { mailboxIds: Object.fromEntries(Array.from({ length: 101 }, () => [randomUUID(), true])) },
    { "keywords/long": null, keywords: { ["a".repeat(129)]: true } },
  ];
  const invalid = [
    {},
    { ifInState: "" },
    { ifInState: "before", create: {} },
    { ifInState: "before", destroy: [first, first] },
    { ifInState: "before", update: { [first]: {} }, destroy: [first] },
    { ifInState: "before", destroy: Array.from({ length: 101 }, () => randomUUID()) },
    { ifInState: "before", update: { "AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA": {} } },
    ...patches.map((patch) => ({ ifInState: "before", update: { [first]: patch } })),
  ];
  for (const value of invalid)
    await assert.rejects(
      mutations.setMessages(actor, session, accountId, value as MessageSetInput),
    );
  assert.equal(attempts, 0);
});

test("whole maps preserve case-sensitive atom data and valid empty keyword maps", async () => {
  const keywords = {
    "foo/bar~baz": true,
    $seen: true,
    Foo: true,
    foo: true,
    "right}": true,
  } as const;
  const values: MessageSetInput = {
    ifInState: "before",
    update: { [first]: { keywords, mailboxIds: { [folder]: true as const } }, [second]: {} },
  };
  await client(result({ updated: { [first]: null, [second]: null } }), (calls) => {
    assert.deepEqual(calls[0]?.[1], { accountId, destroy: [], ...values });
  }).setMessages(actor, session, accountId, values);
});

test("bulk response binding rejects omissions, duplicate and foreign IDs, cross-account results and unexpected creates", async () => {
  const values = { ifInState: "before", update: { [first]: {} }, destroy: [second] };
  const good = result({ updated: { [first]: null }, destroyed: [second] });
  for (const value of [
    { ...good, accountId: randomUUID() },
    { ...good, updated: null },
    { ...good, destroyed: null },
    { ...good, notUpdated: { [first]: { type: "notFound" } } },
    { ...good, destroyed: [second, second] },
    { ...good, notDestroyed: { [second]: { type: "forbidden" } } },
    { ...good, updated: { [randomUUID()]: null } },
    { ...good, updated: { [first]: {} } },
    { ...good, created: { extra: { id: randomUUID() } } },
    { ...good, notCreated: { extra: { type: "forbidden" } } },
    { ...good, notUpdated: { [first]: { type: "PRIVATE ERROR" } } },
  ])
    await assert.rejects(
      client(value).setMessages(actor, session, accountId, values),
      (error) => error instanceof EngineError && error.code === "invalidResponse",
    );
  assert.deepEqual(await client(good).setMessages(actor, session, accountId, values), good);
});

test("empty mutation and mixed outcomes retain complete null/map semantics", async () => {
  const noOp = result({ newState: "before", created: {}, notCreated: {} });
  assert.deepEqual(
    await client(noOp).setMessages(actor, session, accountId, { ifInState: "before" }),
    noOp,
  );
  const mixed = result({ notUpdated: { [first]: { type: "notFound" } }, destroyed: [second] });
  assert.deepEqual(
    await client(mixed).setMessages(actor, session, accountId, {
      ifInState: "before",
      update: { [first]: {} },
      destroy: [second],
    }),
    mixed,
  );
});

test("bulk state/permission errors and uncertain responses are never retried or refreshed", async () => {
  for (const [wire, expected] of [
    ["stateMismatch", "stateMismatch"],
    ["forbidden", "forbidden"],
    ["accountReadOnly", "accountReadOnly"],
    ["serverFail", "unavailable"],
    ["PRIVATE", "rejected"],
  ]) {
    let attempts = 0;
    const mutations = createMessageMutationClient(async () => {
      attempts++;
      return {
        sessionState: "session",
        methodResponses: [["error", { type: wire, description: "PRIVATE" }, "request"]],
      };
    }, failure);
    await assert.rejects(
      mutations.setMessages(actor, session, accountId, { ifInState: "before", destroy: [first] }),
      (error) =>
        error instanceof EngineError &&
        error.code === expected &&
        !error.message.includes("PRIVATE"),
    );
    assert.equal(attempts, 1);
  }
  let attempts = 0;
  await assert.rejects(
    createMessageMutationClient(async () => {
      attempts++;
      throw new EngineError("unavailable", 503);
    }, failure).setMessages(actor, session, accountId, { ifInState: "before", destroy: [first] }),
  );
  assert.equal(attempts, 1);
});

test("single-message writes reuse the supported patch validation before transport", async () => {
  let attempts = 0;
  const mail = createMailClient(async () => {
    attempts++;
    throw Error("Unexpected call");
  }, failure);
  await assert.rejects(
    mail.updateMessage(actor, session, accountId, first, { keywords: true }, "before"),
  );
  assert.equal(attempts, 0);
});

test("message states retain opaque guards, nullable old states and successful no-op states", async () => {
  const guard = "é".repeat(1024);
  const values = Object.freeze({
    ifInState: guard,
    update: Object.freeze({ [first]: Object.freeze({}) }),
  });
  for (const oldState of [null, "canonical-state-different-from-guard", guard]) {
    const wire = result({ oldState, newState: guard, updated: { [first]: null } });
    const actual = await client(wire, (calls) => {
      assert.equal(calls[0]?.[1].ifInState, guard);
    }).setMessages(actor, session, accountId, values);
    assert.deepEqual(actual, wire);
    assert.equal(values.ifInState, guard);
  }
});

test("message input and result states reject oversized UTF8 and ill-formed strings", async () => {
  let attempts = 0;
  const mutations = client(result(), () => attempts++);
  for (const guard of ["", "é".repeat(1025), "x".repeat(2049), "\ud800", "x\udc00"]) {
    await assert.rejects(mutations.setMessages(actor, session, accountId, { ifInState: guard }));
    for (const field of ["oldState", "newState"])
      await assert.rejects(
        client(result({ [field]: guard })).setMessages(actor, session, accountId, {
          ifInState: "before",
        }),
        (error) => error instanceof EngineError && error.code === "invalidResponse",
      );
  }
  assert.equal(attempts, 0);
});

test("typed destination IDs are canonical while shared import map primitives retain their contract", async () => {
  let attempts = 0;
  const mutations = client(result(), () => attempts++);
  const upper = folder.toUpperCase();
  for (const patch of [
    { mailboxIds: { [upper]: true } },
    { [`mailboxIds/${upper}`]: true },
  ] as const)
    await assert.rejects(
      mutations.setMessages(actor, session, accountId, {
        ifInState: "before",
        update: { [first]: patch },
      }),
    );
  await assert.rejects(
    mutations.setMessages(actor, session, accountId.toUpperCase(), { ifInState: "before" }),
  );
  assert.equal(attempts, 0);
  assert(messageMailboxes.safeParse({ [upper]: true }).success);
  assert(messageKeywords.safeParse({ "foo/bar~baz": true }).success);
});

test("operation and whole-map limits reject before walking nested patch values", async () => {
  let attempts = 0;
  const mutations = client(result(), () => attempts++);
  const unreadable = () => {
    throw Error("Nested values must not be read after the count rejects the input");
  };
  const patch = Object.defineProperty({}, "keywords", { enumerable: true, get: unreadable });
  const tooMany = Object.fromEntries(Array.from({ length: 101 }, () => [randomUUID(), patch]));
  const nested = (count: number, key: (n: number) => string) =>
    Object.defineProperties(
      {},
      Object.fromEntries(
        Array.from({ length: count }, (_, n) => [key(n), { enumerable: true, get: unreadable }]),
      ),
    );
  for (const values of [
    { ifInState: "before", update: tooMany },
    {
      ifInState: "before",
      update: { [first]: patch },
      destroy: Array.from({ length: 100 }, () => randomUUID()),
    },
    { ifInState: "before", update: { [first]: { keywords: nested(65, (n) => `k${n}`) } } },
    {
      ifInState: "before",
      update: { [first]: { mailboxIds: nested(101, () => randomUUID()) } },
    },
  ])
    await assert.rejects(
      mutations.setMessages(actor, session, accountId, values),
      (error) => error instanceof Error && error.name === "ZodError",
    );
  assert.equal(attempts, 0);
});

test("item errors retain finite unique roots and strip private diagnostics", async () => {
  const values = { ifInState: "before", update: { [first]: {} } };
  for (const type of ["invalidPatch", "willDestroy", "invalidProperties"]) {
    const wire = result({
      notUpdated: {
        [first]: { type, properties: ["keywords", "mailboxIds"], description: "PRIVATE" },
      },
    });
    const actual = await client(wire).setMessages(actor, session, accountId, values);
    assert.deepEqual(actual.notUpdated?.[first], { type, properties: ["keywords", "mailboxIds"] });
  }
  for (const properties of [["subject"], ["keywords/foo"], ["keywords", "keywords"], ["PRIVATE"]])
    await assert.rejects(
      client(
        result({ notUpdated: { [first]: { type: "invalidProperties", properties } } }),
      ).setMessages(actor, session, accountId, values),
      (error) => error instanceof EngineError && error.code === "invalidResponse",
    );
});

test("single-message and bulk facade composition share complete outcome validation", async () => {
  const good = result({ updated: { [first]: null } });
  for (const wire of [
    { ...good, destroyed: [second] },
    { ...good, notDestroyed: { [second]: { type: "notFound" } } },
    { ...good, updated: { [first]: null, [second]: null } },
    { ...good, updated: null },
    { ...good, notUpdated: { [first]: { type: "forbidden" } } },
    { ...good, newState: "é".repeat(1025) },
    { ...good, accountId: randomUUID() },
  ]) {
    let attempts = 0;
    const mail = createMailClient(async () => {
      attempts++;
      return { sessionState: "session", methodResponses: [["Email/set", wire, "request"]] };
    }, failure);
    await assert.rejects(
      mail.updateMessage(actor, session, accountId, first, {}, "before"),
      (error) => error instanceof EngineError && error.code === "invalidResponse",
    );
    assert.equal(attempts, 1);
  }
  const mail = createMailClient(
    async () => ({ sessionState: "session", methodResponses: [["Email/set", good, "request"]] }),
    failure,
  );
  assert.deepEqual(await mail.updateMessage(actor, session, accountId, first, {}, "before"), good);
  assert.deepEqual(
    await mail.setMessages(actor, session, accountId, {
      ifInState: "before",
      update: { [first]: {} },
    }),
    good,
  );
});

test("single-message helpers preserve finite item failures and never retry writes", async () => {
  for (const [type, expected] of [
    ["notFound", "notFound"],
    ["invalidProperties", "invalidProperties"],
    ["forbidden", "forbidden"],
    ["invalidPatch", "rejected"],
  ]) {
    let attempts = 0;
    const mail = createMailClient(async () => {
      attempts++;
      return {
        sessionState: "session",
        methodResponses: [
          [
            "Email/set",
            result({ notUpdated: { [first]: { type, description: "PRIVATE" } } }),
            "request",
          ],
        ],
      };
    }, failure);
    await assert.rejects(
      mail.updateMessage(actor, session, accountId, first, {}, "before"),
      (error) =>
        error instanceof EngineError &&
        error.code === expected &&
        !error.message.includes("PRIVATE"),
    );
    assert.equal(attempts, 1);
  }
});
