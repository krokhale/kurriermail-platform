import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { z } from "zod";
import { requestCapabilities } from "../src/capabilities";
import { EngineError } from "../src/index";
import { createMailboxClient, type MailboxFilter, type MailboxQuery } from "../src/mailboxes";
import {
  JMAP_CORE,
  JMAP_MAIL,
  JMAP_PREVIEW,
  type JmapResponse,
  type JmapSession,
} from "../src/types";

const account = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const first = "11111111-1111-4111-8111-111111111111";
const second = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const actor = {
  tenantId: randomUUID(),
  authIssuer: "https://auth.example.invalid",
  authSubject: "reader",
};
const session: JmapSession = {
  capabilities: {
    [JMAP_CORE]: {},
    [JMAP_PREVIEW]: {
      supportedMethods: ["Mailbox/query", "Mailbox/get"],
      features: { mailboxQuery: true, resultReferences: true },
    },
  },
  accounts: {},
  primaryAccounts: {},
  username: "reader",
  state: "session",
  apiUrl: "https://engine.example.invalid/jmap",
  uploadUrl: "https://engine.example.invalid/upload/{accountId}",
  downloadUrl: "https://engine.example.invalid/download/{accountId}/{blobId}/{name}",
  eventSourceUrl: "https://engine.example.invalid/events",
};
const failure = (code: string, status?: number) => new EngineError(code, status);
const query = () => ({
  accountId: account,
  queryState: "query-before",
  canCalculateChanges: false,
  position: 0,
  ids: [first, second],
});
const folder = (id: string) => ({
  id,
  name: "Synthetic folder",
  parentId: null,
  role: null,
  sortOrder: 0,
  totalEmails: 0,
  unreadEmails: 0,
  totalThreads: 0,
  unreadThreads: 0,
  isSubscribed: true,
  myRights: { mayReadItems: true },
});
const get = () => ({
  accountId: account,
  state: "get-after",
  list: [folder(second), folder(first)],
  notFound: [] as string[],
});
const one = (value: Record<string, unknown>): JmapResponse => ({
  sessionState: "s",
  methodResponses: [
    ["Mailbox/query", value as JmapResponse["methodResponses"][number][1], "request"],
  ],
});
const page = (): JmapResponse => ({
  sessionState: "s",
  methodResponses: [
    ["Mailbox/query", query(), "query"],
    ["Mailbox/get", get(), "mailboxes"],
  ],
});
function freeze<T>(value: T): T {
  if (value && typeof value === "object") {
    for (const child of Object.values(value)) freeze(child);
    Object.freeze(value);
  }
  return value;
}
const invalid = (error: unknown) =>
  error instanceof EngineError && error.code === "invalidResponse";

test("mailbox queries preserve frozen structured filters, ordering and optional limit", async () => {
  const input: MailboxQuery = freeze({
    filter: {
      operator: "AND",
      conditions: [
        { parentId: null, role: null, name: "café", hasAnyRole: false, isSubscribed: true },
        { operator: "NOT", conditions: [] },
      ],
    },
    sort: [
      { property: "sortOrder", collation: "ignored-on-number" },
      { property: "name", isAscending: false },
    ],
    position: -2,
    anchorOffset: 12,
    limit: 2,
    calculateTotal: true,
    sortAsTree: true,
    filterAsTree: false,
  });
  const before = JSON.stringify(input);
  let calls = 0;
  const client = createMailboxClient(async (_actor, _session, methods) => {
    calls++;
    assert.deepEqual(methods, [["Mailbox/query", { accountId: account, ...input }, "request"]]);
    return one({ ...query(), position: 1, total: 3 });
  }, failure);
  const result = await client.queryMailboxes(actor, session, account, input);
  assert.deepEqual(result.ids, [first, second]);
  assert.equal(result.position, 1);
  assert.equal(result.limit, undefined);
  assert.equal(JSON.stringify(input), before);
  assert.equal(calls, 1);
});

test("omitted and null query limits stay raw; empty operators and zero pages remain reads", async () => {
  for (const value of [{}, { limit: null }, { limit: 0 }, { filter: null, sort: null }]) {
    const client = createMailboxClient(async (_actor, _session, calls) => {
      assert.deepEqual(calls[0]?.[1], { accountId: account, ...value });
      return one({ ...query(), ids: [], ...(value.limit === 0 ? {} : { limit: 1000 }) });
    }, failure);
    assert.deepEqual((await client.queryMailboxes(actor, session, account, value)).ids, []);
  }
  for (const operator of ["AND", "OR", "NOT"] as const) {
    const client = createMailboxClient(async () => one({ ...query(), ids: [] }), failure);
    await client.queryMailboxes(actor, session, account, { filter: { operator, conditions: [] } });
  }
  let calls = 0;
  const client = createMailboxClient(async (_actor, _session, methods) => {
    calls++;
    assert.equal(methods[0]?.[1].limit, 0);
    return {
      sessionState: "s",
      methodResponses: [
        ["Mailbox/query", { ...query(), ids: [] }, "query"],
        ["Mailbox/get", { ...get(), list: [] }, "mailboxes"],
      ],
    };
  }, failure);
  const result = await client.getMailboxListPage(actor, session, account, { limit: 0 });
  assert.deepEqual(result.mailboxes.list, []);
  assert.equal(calls, 1);
});

test("one mailbox page batch keeps separate states and legitimate missing selections", async () => {
  const input = freeze({ filter: { parentId: null }, sortAsTree: true });
  let calls = 0;
  const client = createMailboxClient(async (_actor, _session, methods) => {
    calls++;
    assert.deepEqual(methods, [
      ["Mailbox/query", { accountId: account, ...input, limit: 50 }, "query"],
      [
        "Mailbox/get",
        { accountId: account, "#ids": { resultOf: "query", name: "Mailbox/query", path: "/ids" } },
        "mailboxes",
      ],
    ]);
    return {
      sessionState: "s",
      methodResponses: [
        ["Mailbox/query", query(), "query"],
        ["Mailbox/get", { ...get(), list: [folder(second)], notFound: [first] }, "mailboxes"],
      ],
    };
  }, failure);
  const result = await client.getMailboxListPage(actor, session, account, input);
  assert.equal(result.query.queryState, "query-before");
  assert.equal(result.mailboxes.state, "get-after");
  assert.deepEqual(
    result.mailboxes.list.map((item) => item.id),
    [second],
  );
  assert.deepEqual(result.mailboxes.notFound, [first]);
  assert.equal(calls, 1);
});

test("preview query/page gates differ; standard Mail/Core needs no vendor feature", async () => {
  let calls = 0;
  const client = createMailboxClient(async (_actor, _session, methods) => {
    calls++;
    if (methods.length === 2) {
      assert.deepEqual(
        requestCapabilities(_session, methods, () => failure("unsupportedCapability")),
        [JMAP_CORE, JMAP_MAIL],
      );
      return page();
    }
    return one(query());
  }, failure);
  const old = {
    ...session,
    capabilities: {
      [JMAP_CORE]: {},
      [JMAP_PREVIEW]: { supportedMethods: ["Mailbox/query", "Mailbox/get"] },
    },
  };
  const unsupported = (e: unknown) =>
    e instanceof EngineError && e.code === "unsupportedCapability";
  await assert.rejects(client.queryMailboxes(actor, old, account), unsupported);
  await assert.rejects(client.getMailboxListPage(actor, old, account), unsupported);
  assert.equal(calls, 0);
  const queryOnly = {
    ...old,
    capabilities: {
      [JMAP_CORE]: {},
      [JMAP_PREVIEW]: {
        supportedMethods: ["Mailbox/query", "Mailbox/get"],
        features: { mailboxQuery: true },
      },
    },
  };
  await client.queryMailboxes(actor, queryOnly, account);
  await assert.rejects(client.getMailboxListPage(actor, queryOnly, account), unsupported);
  assert.equal(calls, 1);
  const standardPage = await client.getMailboxListPage(
    actor,
    { ...old, capabilities: { [JMAP_CORE]: {}, [JMAP_MAIL]: {} } },
    account,
  );
  assert.deepEqual(
    standardPage.mailboxes.list.map((item) => item.id),
    [second, first],
  );
  assert.equal(calls, 2);
});

test("lower queries retain the full thousand-ID window and exact filter budget boundaries", async () => {
  const ids = Array.from({ length: 1000 }, () => randomUUID());
  let calls = 0;
  const client = createMailboxClient(async (_actor, _session, methods) => {
    calls++;
    assert.equal(methods.length, 1);
    return one({ ...query(), ids });
  }, failure);
  const result = await client.queryMailboxes(actor, session, account, { limit: 1000 });
  assert.deepEqual(result.ids, ids);
  assert.equal(calls, 1);
  let deep: MailboxFilter = {};
  for (let i = 0; i < 7; i++) deep = { operator: "AND", conditions: [deep] };
  const allowed: MailboxFilter[] = [
    deep,
    { name: "é".repeat(512) },
    {
      operator: "AND",
      conditions: [...Array.from({ length: 31 }, () => ({ name: "a" })), {}],
    },
  ];
  const empty = createMailboxClient(async () => one({ ...query(), ids: [] }), failure);
  for (const filter of allowed) await empty.queryMailboxes(actor, session, account, { filter });
});

test("mailbox query preflight rejects malformed inputs and cumulative filter excess without HTTP", async () => {
  let calls = 0;
  const client = createMailboxClient(async () => {
    calls++;
    return one(query());
  }, failure);
  let deep: MailboxFilter = {};
  for (let i = 0; i < 8; i++) deep = { operator: "AND", conditions: [deep] };
  const cycle = { operator: "AND", conditions: [] as unknown[] };
  cycle.conditions.push(cycle);
  const bad = [
    { collapseThreads: false },
    { position: null },
    { position: 1.5 },
    { position: Number.MAX_SAFE_INTEGER + 1 },
    { anchor: first.replaceAll("-", "") },
    { anchorOffset: "1" },
    { limit: 1001 },
    { limit: -1 },
    { sortAsTree: null },
    { calculateTotal: null },
    { filter: { parentId: "#new" } },
    { filter: { role: "x".repeat(256) } },
    { filter: { name: "\0" } },
    { filter: { name: "é".repeat(513) } },
    { filter: { name: "\ud800" } },
    { filter: { unknown: true } },
    { filter: deep },
    { filter: cycle },
    { filter: { operator: "AND", conditions: Array.from({ length: 32 }, () => ({ name: "x" })) } },
    { sort: [{ property: "receivedAt" }] },
    { sort: [{ property: "name", isAscending: null }] },
    { sort: [{ property: "name", keyword: "x" }] },
  ];
  for (const value of bad)
    await assert.rejects(
      client.queryMailboxes(actor, session, account, value as MailboxQuery),
      z.ZodError,
    );
  for (const value of [{ limit: null }, { limit: 101 }])
    await assert.rejects(
      client.getMailboxListPage(actor, session, account, value as never),
      z.ZodError,
    );
  for (const value of [account.toUpperCase(), account.replaceAll("-", "")])
    await assert.rejects(client.queryMailboxes(actor, session, value), z.ZodError);
  assert.equal(calls, 0);
});

test("query responses bind account, unique IDs, requested totals and legal result windows", async () => {
  const cases: { value: Record<string, unknown>; input?: MailboxQuery }[] = [
    { value: { ...query(), accountId: randomUUID() } },
    { value: { ...query(), ids: [first, first] } },
    { value: { ...query(), ids: [second.toUpperCase()] } },
    { value: { ...query(), total: 2 } },
    { value: query(), input: { calculateTotal: true } },
    { value: query(), input: { limit: 1 } },
    { value: { ...query(), position: -1 } },
    { value: query(), input: { position: 3 } },
    { value: { ...query(), total: 1 }, input: { calculateTotal: true } },
    { value: { ...query(), position: 2, total: 2 }, input: { position: 2, calculateTotal: true } },
    { value: { ...query(), ids: Array.from({ length: 1001 }, randomUUID) } },
  ];
  for (const c of cases) {
    let calls = 0;
    const client = createMailboxClient(async () => {
      calls++;
      return one(c.value);
    }, failure);
    await assert.rejects(client.queryMailboxes(actor, session, account, c.input), invalid);
    assert.equal(calls, 1);
  }
});

test("query page rejects malformed Get partitions and duplicate or foreign response tuples", async () => {
  const badGets = [
    { ...get(), list: [folder(first)] },
    { ...get(), list: [folder(first), folder(first)] },
    { ...get(), list: [folder(first), folder(randomUUID())] },
    { ...get(), notFound: [first] },
    { ...get(), accountId: randomUUID() },
  ];
  for (const value of badGets) {
    const client = createMailboxClient(
      async () => ({
        sessionState: "s",
        methodResponses: [
          ["Mailbox/query", query(), "query"],
          ["Mailbox/get", value, "mailboxes"],
        ],
      }),
      failure,
    );
    await assert.rejects(client.getMailboxListPage(actor, session, account), invalid);
  }
  const valid = page();
  const malformed = [
    { ...valid, methodResponses: [valid.methodResponses[0], valid.methodResponses[0]] },
    { ...valid, methodResponses: [...valid.methodResponses, ["Core/echo", {}, "other"]] },
  ];
  for (const value of malformed) {
    const client = createMailboxClient(async () => value as JmapResponse, failure);
    await assert.rejects(client.getMailboxListPage(actor, session, account), invalid);
  }
});

test("finite query failures and between-call Get denial propagate without retry or diagnostics", async () => {
  for (const code of [
    "tooManyObjects",
    "tooLarge",
    "unsupportedFilter",
    "unsupportedSort",
    "anchorNotFound",
    "cannotCalculateChanges",
  ]) {
    let calls = 0;
    const client = createMailboxClient(async () => {
      calls++;
      return {
        sessionState: "s",
        methodResponses: [["error", { type: code, description: "PRIVATE" }, "request"]],
      };
    }, failure);
    await assert.rejects(
      client.queryMailboxes(actor, session, account),
      (e: unknown) =>
        e instanceof EngineError &&
        e.code === code &&
        !e.retryable &&
        !e.message.includes("PRIVATE"),
    );
    assert.equal(calls, 1);
  }
  let calls = 0;
  const client = createMailboxClient(async () => {
    calls++;
    return {
      sessionState: "s",
      methodResponses: [
        ["Mailbox/query", query(), "query"],
        ["error", { type: "accountNotFound" }, "mailboxes"],
      ],
    };
  }, failure);
  await assert.rejects(
    client.getMailboxListPage(actor, session, account),
    (e: unknown) => e instanceof EngineError && e.code === "accountNotFound",
  );
  assert.equal(calls, 1);
});
