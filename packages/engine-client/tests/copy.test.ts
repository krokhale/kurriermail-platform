import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { type CopyInput, createCopyClient } from "../src/copy";
import { EngineError } from "../src/index";
import type { JmapSession, Json, MethodCall } from "../src/types";

const actor = {
  tenantId: randomUUID(),
  authIssuer: "https://auth.example.invalid",
  authSubject: "alice",
};
const session = {} as JmapSession;
const source = randomUUID(),
  target = randomUUID(),
  original = randomUUID(),
  missing = randomUUID(),
  folder = randomUUID();
const firstCopy = { id: randomUUID(), blobId: "raw-one", threadId: randomUUID(), size: 10 };
const secondCopy = { id: randomUUID(), blobId: "raw-two", threadId: randomUUID(), size: 10 };
const intent = {
  fromAccountId: source,
  accountId: target,
  mutationId: randomUUID(),
  create: {
    good: { id: original, mailboxIds: { [folder]: true } },
    missing: { id: missing, mailboxIds: { [folder]: true } },
  },
  onSuccessDestroyOriginal: true,
  destroyFromIfInState: "frozen-source",
} satisfies CopyInput;
const primary = {
  fromAccountId: source,
  accountId: target,
  oldState: "target-old",
  newState: "target-new",
  created: { good: firstCopy },
  notCreated: { missing: { type: "notFound", description: "PRIVATE SUBJECT" } },
};
const set = {
  accountId: source,
  oldState: "source-old",
  newState: "source-new",
  created: null,
  notCreated: null,
  updated: null,
  notUpdated: null,
  destroyed: [original],
  notDestroyed: null,
};
const failure = (code: string, status?: number) => new EngineError(code, status);
function client(responses: MethodCall[]) {
  let attempts = 0;
  return {
    value: createCopyClient(async () => {
      attempts++;
      return { sessionState: "session", methodResponses: responses };
    }, failure),
    attempts: () => attempts,
  };
}
const tuple = (name: string, body: Record<string, Json>): MethodCall => [name, body, "copy"];

test("copy preserves partial created IDs and separately reports a failed cleanup", async () => {
  let sent: unknown;
  const api = createCopyClient(async (receivedActor, receivedSession, calls) => {
    assert.equal(receivedActor, actor);
    assert.equal(receivedSession, session);
    sent = calls[0];
    return {
      sessionState: "s",
      methodResponses: [
        tuple("Email/copy", primary),
        tuple("error", { type: "stateMismatch", description: "PRIVATE SOURCE STATE" }),
      ],
    };
  }, failure);
  const before = JSON.stringify(intent);
  const result = await api.copyMessages(actor, session, intent);
  assert.deepEqual(sent, [
    "Email/copy",
    {
      fromAccountId: source,
      accountId: target,
      create: intent.create,
      onSuccessDestroyOriginal: true,
      destroyFromIfInState: "frozen-source",
      kurrierClientMutationId: intent.mutationId,
    },
    "copy",
  ]);
  assert.equal(JSON.stringify(intent), before);
  assert.equal(result.copy.created?.good?.id, firstCopy.id);
  assert.deepEqual(result.copy.notCreated?.missing, { type: "notFound" });
  assert.deepEqual(result.cleanup, { method: "error", error: { type: "stateMismatch" } });
  assert(!JSON.stringify(result).includes("PRIVATE"));
});

test("repeated copies of one original deduplicate cleanup outcomes and retain safety failures", async () => {
  const request = { ...intent, create: { one: intent.create.good, two: intent.create.good } };
  const copied = { ...primary, created: { one: firstCopy, two: secondCopy }, notCreated: null };
  for (const cleanup of [
    set,
    {
      ...set,
      destroyed: null,
      notDestroyed: { [original]: { type: "forbidden", description: "PRIVATE POLICY" } },
    },
  ]) {
    const fixture = client([tuple("Email/copy", copied), tuple("Email/set", cleanup)]);
    const result = await fixture.value.copyMessages(actor, session, request);
    assert.equal(Object.keys(result.copy.created ?? {}).length, 2);
    assert.equal(result.cleanup?.method, "Email/set");
    if (result.cleanup?.method === "Email/set")
      assert.equal(
        (result.cleanup.result.destroyed?.length ?? 0) +
          Object.keys(result.cleanup.result.notDestroyed ?? {}).length,
        1,
      );
    assert(!JSON.stringify(result).includes("PRIVATE"));
    assert.equal(fixture.attempts(), 1);
  }
});

test("zero-success and empty requests have no invented implicit deletion", async () => {
  const requests: CopyInput[] = [
    { ...intent, create: { missing: intent.create.missing } },
    { ...intent, create: {} },
  ];
  for (const request of requests) {
    const copied = {
      ...primary,
      created: null,
      notCreated: Object.keys(request.create).length ? { missing: { type: "notFound" } } : null,
    };
    const fixture = client([tuple("Email/copy", copied)]);
    assert.equal((await fixture.value.copyMessages(actor, session, request)).cleanup, null);
    assert.equal(fixture.attempts(), 1);
  }
});

test("copy response binding and complete outcome partitions reject malformed success", async () => {
  const cases: MethodCall[][] = [
    [tuple("Email/copy", { ...primary, fromAccountId: randomUUID() }), tuple("Email/set", set)],
    [tuple("Email/copy", { ...primary, accountId: randomUUID() }), tuple("Email/set", set)],
    [tuple("Email/copy", { ...primary, notCreated: null }), tuple("Email/set", set)],
    [
      tuple("Email/copy", { ...primary, created: { good: { ...firstCopy, id: original } } }),
      tuple("Email/set", set),
    ],
    [tuple("Email/copy", primary)],
    [tuple("Email/copy", primary), tuple("Email/set", { ...set, accountId: target })],
    [tuple("Email/copy", primary), tuple("Email/set", { ...set, destroyed: [missing] })],
    [
      tuple("Email/copy", primary),
      tuple("Email/set", { ...set, notDestroyed: { [original]: { type: "forbidden" } } }),
    ],
    [tuple("Email/copy", primary), tuple("error", { type: "providerPrivateDiagnostic" })],
    [tuple("error", { type: "providerPrivateDiagnostic" })],
  ];
  for (const responses of cases) {
    const fixture = client(responses);
    await assert.rejects(
      fixture.value.copyMessages(actor, session, intent),
      (e) => e instanceof EngineError && e.code === "invalidResponse",
    );
    assert.equal(fixture.attempts(), 1);
  }
  const fixture = client([tuple("Email/copy", primary), tuple("Email/set", set)]);
  await assert.rejects(
    fixture.value.copyMessages(actor, session, { ...intent, onSuccessDestroyOriginal: false }),
    (e) => e instanceof EngineError && e.code === "invalidResponse",
  );
});

test("copy input rejects same-account writes, unguarded moves and MIME overrides before transport", async () => {
  const fixture = client([]);
  for (const request of [
    { ...intent, accountId: source },
    { ...intent, destroyFromIfInState: undefined },
    { ...intent, destroyFromIfInState: null },
    { ...intent, destroyFromIfInState: "" },
    { ...intent, mutationId: "not-a-uuid" },
    { ...intent, create: { good: { ...intent.create.good, mailboxIds: {} } } },
    { ...intent, create: { good: { ...intent.create.good, subject: "Cannot rewrite MIME" } } },
    { ...intent, create: { good: { ...intent.create.good, keywords: { "bad flag": true } } } },
    {
      ...intent,
      create: Object.fromEntries(
        Array.from({ length: 101 }, (_, i) => [`item-${i}`, intent.create.good]),
      ),
    },
  ])
    await assert.rejects(fixture.value.copyMessages(actor, session, request as CopyInput));
  assert.equal(fixture.attempts(), 0);
});

test("uncertain copy is never automatically replayed; explicit retries retain the frozen intent", async () => {
  const requests: string[] = [];
  const api = createCopyClient(async (_actor, _session, calls) => {
    requests.push(JSON.stringify(calls));
    if (requests.length === 1) throw new EngineError("unavailable", 503);
    return {
      sessionState: "s",
      methodResponses: [
        tuple("Email/copy", primary),
        tuple("error", { type: "serverFail", description: "PRIVATE DATABASE" }),
      ],
    };
  }, failure);
  await assert.rejects(
    api.copyMessages(actor, session, intent),
    (e) => e instanceof EngineError && e.code === "unavailable",
  );
  assert.equal(requests.length, 1);
  const result = await api.copyMessages(actor, session, intent);
  assert.equal(requests.length, 2);
  assert.equal(requests[0], requests[1]);
  assert.equal(result.copy.created?.good?.id, firstCopy.id);
  assert.deepEqual(result.cleanup, { method: "error", error: { type: "serverFail" } });
  const denied = client([
    tuple("error", { type: "fromAccountNotFound", description: "PRIVATE ACCOUNT" }),
  ]);
  await assert.rejects(
    denied.value.copyMessages(actor, session, intent),
    (e) =>
      e instanceof EngineError &&
      e.code === "fromAccountNotFound" &&
      !e.message.includes("PRIVATE"),
  );
});

test("copy dates preserve exact UTC strings and representable trailing zeros", async () => {
  for (const receivedAt of [
    "2000-01-01T00:00:00Z",
    "0000-01-01T00:00:00.000001Z",
    "9999-12-31T23:59:59.999999Z",
    "1969-12-31T23:59:59.999999Z",
    "2000-01-01T00:00:00.1234560000Z",
    `2000-01-01T00:00:00.123456${"0".repeat(13)}Z`,
  ]) {
    let sent: unknown;
    let attempts = 0;
    const api = createCopyClient(async (_actor, _session, calls) => {
      attempts++;
      sent = calls[0]?.[1];
      return {
        sessionState: "s",
        methodResponses: [
          tuple("Email/copy", { ...primary, created: { good: firstCopy }, notCreated: null }),
        ],
      };
    }, failure);
    const request: CopyInput = {
      fromAccountId: source,
      accountId: target,
      mutationId: randomUUID(),
      create: { good: { ...intent.create.good, receivedAt } },
    };
    const frozen = JSON.stringify(request);
    const result = await api.copyMessages(actor, session, request);
    assert.equal(attempts, 1);
    assert.equal(JSON.stringify(request), frozen);
    assert.deepEqual(sent, {
      fromAccountId: source,
      accountId: target,
      create: request.create,
      kurrierClientMutationId: request.mutationId,
    });
    assert.equal(result.copy.created?.good?.id, firstCopy.id);
    assert.equal(result.cleanup, null);
  }
});

test("copy dates reject original submicroseconds and native lexical exceptions before transport", async () => {
  const fixture = client([
    tuple("Email/copy", { ...primary, created: { good: firstCopy }, notCreated: null }),
  ]);
  for (const receivedAt of [
    "2000-01-01T00:00:00.1234567Z",
    "2000-01-01T00:00:00.123456001Z",
    "2000-01-01T00:00:00.1234560001Z",
    `2000-01-01T00:00:00.123456${"0".repeat(12)}1Z`,
    "2000-01-01T00:00:00.0000010001Z",
    "2000-01-01T00:00:00.0000000001Z",
    "2000-01-01T00:00:00.0Z",
    "2000-01-01T00:00:00.0000000000Z",
    `2000-01-01T00:00:00.123456${"0".repeat(14)}Z`,
    "2000-01-01T00:00:00+01:00",
    "2000-01-01t00:00:00z",
    "2016-12-31T23:59:60Z",
    "+002000-01-01T00:00:00Z",
  ])
    await assert.rejects(
      fixture.value.copyMessages(actor, session, {
        fromAccountId: source,
        accountId: target,
        mutationId: randomUUID(),
        create: { good: { ...intent.create.good, receivedAt } },
      }),
      { name: "ZodError" },
    );
  assert.equal(fixture.attempts(), 0);
});
