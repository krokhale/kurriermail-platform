import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError } from "../src/index";
import { createMailClient, type MessageQuery } from "../src/mail";
import type { Call } from "../src/method";
import type { JmapSession, Json, MethodCall } from "../src/types";

const account = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const first = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const second = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const missing = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
const foreign = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee";
const threadA = "11111111-1111-4111-8111-111111111111";
const threadB = "22222222-2222-4222-8222-222222222222";
const unreadMissing = "ffffffff-ffff-4fff-8fff-ffffffffffff";
const folder = "12345678-1234-4234-8234-123456789abc";
const actor = {
  tenantId: randomUUID(),
  authIssuer: "https://auth.example.invalid",
  authSubject: "a",
};
const session = {} as JmapSession;
const failure = (code: string, status?: number) => new EngineError(code, status);
type Body = Record<string, Json>;
const q = (ids = [first, second], extra: Body = {}): Body => ({
  accountId: account,
  queryState: "opaque-query-state",
  canCalculateChanges: false,
  position: 0,
  ids,
  ...extra,
});
const invalidResponse = (error: unknown) =>
  error instanceof EngineError && error.code === "invalidResponse";
function queryClient(body: Body, name = "Email/query", callId = "request") {
  let attempts = 0;
  let sent: MethodCall[] = [];
  return {
    value: createMailClient(async (_actor, _session, calls) => {
      attempts++;
      sent = calls;
      return { sessionState: "s", methodResponses: [[name, body, callId]] };
    }, failure),
    attempts: () => attempts,
    sent: () => sent,
  };
}

test("query helper keeps optional input and explicit50 default, forwards null and large safe limits unchanged", async () => {
  const cases: [MessageQuery | undefined, number | null][] = [
    [undefined, 50],
    [{}, 50],
    [{ limit: undefined }, 50],
    [{ limit: null }, null],
    [{ limit: 1001 }, 1001],
    [{ limit: Number.MAX_SAFE_INTEGER }, Number.MAX_SAFE_INTEGER],
    [{ limit: 0 }, 0],
  ];
  for (const [input, limit] of cases) {
    const before = JSON.stringify(input);
    const fixture = queryClient(q(limit === 0 ? [] : undefined));
    const result = await fixture.value.queryMessages(actor, session, account, input);
    assert.equal(fixture.attempts(), 1);
    assert.equal(fixture.sent()[0]?.[1].limit, limit);
    assert.equal(JSON.stringify(input), before);
    assert.equal(result.total, undefined);
    assert.equal(result.limit, undefined);
  }
});

test("query inputs preserve filters, sort, negative windows and existing iterative8/64 boundary", async () => {
  const input: MessageQuery = {
    filter: { operator: "AND", conditions: [{ inMailbox: folder }, { subject: "雪_% literal" }] },
    sort: [
      { property: "hasKeyword", keyword: "$seen" },
      { property: "size", isAscending: false },
    ],
    position: -2,
    limit: null,
    calculateTotal: true,
    collapseThreads: true,
  };
  const fixture = queryClient(q(undefined, { position: 3, total: 5, limit: 1000 }));
  const before = JSON.stringify(input);
  const result = await fixture.value.queryMessages(actor, session, account, input);
  assert.deepEqual(fixture.sent()[0], ["Email/query", { accountId: account, ...input }, "request"]);
  assert.equal(JSON.stringify(input), before);
  assert.deepEqual(result.ids, [first, second]);
  let depth: MessageQuery["filter"] = {};
  for (let i = 0; i < 7; i++) depth = { operator: "AND", conditions: [depth] };
  for (const filter of [
    depth,
    { operator: "OR", conditions: Array.from({ length: 63 }, () => ({})) },
  ]) {
    const bounded = queryClient(q([]));
    await bounded.value.queryMessages(actor, session, account, { filter } as MessageQuery);
    assert.equal(bounded.attempts(), 1);
  }
});

test("query native input rejects aliases, unsafe numbers and malformed text before transport", async () => {
  const fixture = queryClient(q([]));
  const bad: unknown[] = [
    { limit: -1 },
    { limit: 1.5 },
    { limit: Number.MAX_SAFE_INTEGER + 1 },
    { limit: Infinity },
    { position: Number.MAX_SAFE_INTEGER + 1 },
    { anchorOffset: NaN },
    { filter: { minSize: -1 } },
    { filter: { maxSize: Number.MAX_SAFE_INTEGER + 1 } },
    { anchor: first.toUpperCase() },
    { filter: { inMailbox: folder.toUpperCase() } },
    { filter: { inMailboxOtherThan: [folder.replaceAll("-", "")] } },
    { filter: { subject: "\ud800" } },
    { filter: { from: "bad\0text" } },
    { filter: null },
    { sort: null },
    { position: null },
    { calculateTotal: null },
    { collapseThreads: null },
    { unexpected: false },
  ];
  for (const input of bad)
    await assert.rejects(
      fixture.value.queryMessages(actor, session, account, input as MessageQuery),
    );
  await assert.rejects(fixture.value.queryMessages(actor, session, account.toUpperCase()));
  assert.equal(fixture.attempts(), 0);
});

test("query output rejects wrong accounts, aliases, duplicate IDs, byte states and malformed cardinality", async () => {
  const noIds = q();
  delete noIds.ids;
  const cases: Body[] = [
    q([first, first]),
    q([first.toUpperCase()]),
    q(["unknown"]),
    q(undefined, { accountId: foreign }),
    q(undefined, { accountId: account.toUpperCase() }),
    noIds,
    q(undefined, { queryState: "" }),
    q(undefined, { queryState: "é".repeat(1025) }),
    q(undefined, { queryState: "\ud800" }),
    q(undefined, { queryState: false }),
    q(undefined, { position: -1 }),
    q(undefined, { position: 0.5 }),
    q(undefined, { position: Number.MAX_SAFE_INTEGER + 1 }),
    q(undefined, { position: 1 }),
    q(undefined, { total: 2 }),
    q(undefined, { limit: 3 }),
    q(undefined, { limit: 1 }),
    q(undefined, { limit: -1 }),
    q(undefined, { canCalculateChanges: "yes" }),
    q([first, second, missing]),
    q(undefined, { ids: null }),
  ];
  for (const body of cases) {
    const fixture = queryClient(body);
    await assert.rejects(
      fixture.value.queryMessages(actor, session, account, { limit: 2 }),
      invalidResponse,
    );
    assert.equal(fixture.attempts(), 1);
  }
});

test("query windows accept lower server limits, optional limits and empty positions beyond total", async () => {
  const cases: [MessageQuery, Body][] = [
    [{ limit: 5 }, q([first], { limit: 1 })],
    [{ limit: 0, calculateTotal: true }, q([], { limit: 0, total: 10 })],
    [{ position: 100, calculateTotal: true }, q([], { position: 100, total: 0 })],
    [{ position: -100, calculateTotal: true }, q(undefined, { total: 2 })],
    [{ position: -1, limit: 1, calculateTotal: true }, q([first], { position: 9, total: 10 })],
    [{ position: -1, limit: 1 }, q([first], { position: 9 })],
    [
      { anchor: first, anchorOffset: 2, calculateTotal: true },
      q([second], { position: 9, total: 10 }),
    ],
    [{ anchor: first, position: Number.MAX_SAFE_INTEGER }, q([second])],
    [{ position: 2, anchorOffset: 50 }, q([first], { position: 2 })],
  ];
  for (const [input, body] of cases) {
    const fixture = queryClient(body);
    assert.deepEqual(
      (await fixture.value.queryMessages(actor, session, account, input)).ids,
      body.ids,
    );
    assert.equal(fixture.attempts(), 1);
  }
});

test("query window rejects missing or unexpected totals, wrong positions and intervals beyond total", async () => {
  const cases: [MessageQuery, Body][] = [
    [{ calculateTotal: true }, q()],
    [{ calculateTotal: false }, q(undefined, { total: 2 })],
    [{ calculateTotal: true }, q(undefined, { total: 1 })],
    [{ calculateTotal: true }, q([first], { total: 0 })],
    [{ position: 3, calculateTotal: true }, q(undefined, { position: 3, total: 4 })],
    [{ position: 3 }, q(undefined, { position: 2 })],
    [{ position: -1, limit: 1, calculateTotal: true }, q([first], { position: 8, total: 10 })],
    [{ calculateTotal: true }, q([], { total: -1 })],
    [{ calculateTotal: true }, q([], { total: Number.MAX_SAFE_INTEGER + 1 })],
  ];
  for (const [input, body] of cases)
    await assert.rejects(
      queryClient(body).value.queryMessages(actor, session, account, input),
      invalidResponse,
    );
});

test("query cap and opaque Unicode state boundaries preserve ordered IDs without state advancement rules", async () => {
  const ids = Array.from({ length: 1000 }, () => randomUUID());
  const fixture = queryClient(q(ids, { queryState: "é".repeat(1024), limit: 1000 }));
  const input = { limit: Number.MAX_SAFE_INTEGER };
  for (let i = 0; i < 2; i++) {
    const result = await fixture.value.queryMessages(actor, session, account, input);
    assert.deepEqual(result.ids, ids);
    assert.equal(result.queryState, "é".repeat(1024));
  }
  assert.equal(fixture.attempts(), 2);
  await assert.rejects(
    queryClient(q([...ids, randomUUID()])).value.queryMessages(actor, session, account, {
      limit: null,
    }),
    invalidResponse,
  );
});

test("query safe method errors and malformed tuples never retry or expose descriptions", async () => {
  for (const type of [
    "forbidden",
    "accountNotFound",
    "anchorNotFound",
    "unsupportedFilter",
    "unsupportedSort",
    "tooManyObjects",
    "cannotCalculateChanges",
    "serverFail",
    "privateFailure",
  ]) {
    const fixture = queryClient({ type, description: "PRIVATE CURSOR DATA" }, "error");
    await assert.rejects(
      fixture.value.queryMessages(actor, session, account),
      (error) =>
        error instanceof EngineError &&
        error.code ===
          (type === "serverFail" ? "unavailable" : type === "privateFailure" ? "rejected" : type) &&
        !error.message.includes("PRIVATE"),
    );
    assert.equal(fixture.attempts(), 1);
  }
  for (const [name, id] of [
    ["Email/get", "request"],
    ["Email/query", "other"],
  ]) {
    assert(name && id);
    const fixture = queryClient(q(), name, id);
    await assert.rejects(fixture.value.queryMessages(actor, session, account), invalidResponse);
    assert.equal(fixture.attempts(), 1);
  }
});

const aliases = [
  "query",
  "emails",
  "threads",
  "unreadQuery",
  "unread",
  "starredQuery",
  "starred",
] as const;
type Alias = (typeof aliases)[number];
type Frames = Record<Alias, Body>;
const names: Record<Alias, string> = {
  query: "Email/query",
  emails: "Email/get",
  threads: "Thread/get",
  unreadQuery: "Email/query",
  unread: "Email/get",
  starredQuery: "Email/query",
  starred: "Email/get",
};
function summary(id: string, threadId: string): Body {
  return {
    id,
    blobId: `e_${id}`,
    threadId,
    mailboxIds: { [folder]: true },
    keywords: {},
    size: 1,
    receivedAt: "2026-12-19T00:00:00Z",
    subject: null,
    from: null,
    to: null,
    cc: null,
    bcc: null,
    replyTo: null,
    sender: null,
    messageId: null,
    inReplyTo: null,
    references: null,
    sentAt: null,
    preview: "",
    hasAttachment: false,
  };
}
function frames(): Frames {
  return {
    query: q([second, missing, first], { total: 3, limit: 3, queryState: "main-query" }),
    emails: {
      accountId: account,
      state: "email-after-query",
      list: [summary(first, threadA), summary(second, threadB)],
      notFound: [missing],
    },
    threads: {
      accountId: account,
      state: "thread-after-email",
      list: [
        { id: threadB, emailIds: [second, foreign] },
        { id: threadA, emailIds: [first, unreadMissing] },
      ],
      notFound: [],
    },
    unreadQuery: q([second, unreadMissing], { total: 2, limit: 3, queryState: "unread-later" }),
    unread: {
      accountId: account,
      state: "email-after-unread",
      list: [{ id: second, threadId: threadB }],
      notFound: [unreadMissing],
    },
    starredQuery: q([first], { total: 1, limit: 3, queryState: "starred-latest" }),
    starred: {
      accountId: account,
      state: "email-after-starred",
      list: [{ id: first, threadId: threadA }],
      notFound: [],
    },
  };
}
function pageClient(bodies: Frames, omit?: Alias, errorAlias?: Alias) {
  let attempts = 0;
  let sent: MethodCall[] = [];
  const call: Call = async (_actor, _session, calls) => {
    attempts++;
    sent = calls;
    return {
      sessionState: "s",
      methodResponses: aliases
        .filter((a) => a !== omit)
        .map((alias) =>
          alias === errorAlias
            ? ["error", { type: "forbidden", description: "PRIVATE FOLDER" }, alias]
            : [names[alias], bodies[alias], alias],
        ),
    };
  };
  return { value: createMailClient(call, failure), attempts: () => attempts, sent: () => sent };
}

test("one page batch preserves query ordering, missing selections, independent states and full thread members", async () => {
  const fixture = pageClient(frames());
  const page = await fixture.value.getMailboxPage(actor, session, account, folder, 3);
  assert.equal(fixture.attempts(), 1);
  assert.deepEqual(
    fixture.sent().map((item) => item[0]),
    aliases.map((alias) => names[alias]),
  );
  assert.deepEqual(
    page.list.map((item) => item.id),
    [second, first],
  );
  assert.deepEqual(page.messages.notFound, [missing]);
  assert.equal(page.query.queryState, "main-query");
  assert.equal(page.messages.state, "email-after-query");
  assert.equal(page.threads.state, "thread-after-email");
  assert.deepEqual(page.threads.list[0]?.emailIds, [second, foreign]);
  assert.deepEqual(page.flags, {
    [threadA]: { unread: false, starred: true },
    [threadB]: { unread: true, starred: false },
  });
  const properties = fixture.sent()[1]?.[1].properties;
  assert(Array.isArray(properties));
  for (const field of ["bodyValues", "textBody", "htmlBody", "attachments", "bodyStructure"])
    assert(!properties.includes(field));
});

test("all three page query aliases use the same account, uniqueness, bound and total validation", async () => {
  for (const alias of ["query", "unreadQuery", "starredQuery"] as const)
    for (const patch of [
      { ids: [first, first] },
      { accountId: foreign },
      { limit: 4 },
      { queryState: "" },
    ]) {
      const bodies = frames();
      Object.assign(bodies[alias], patch);
      const fixture = pageClient(bodies);
      await assert.rejects(
        fixture.value.getMailboxPage(actor, session, account, folder, 3),
        invalidResponse,
      );
      assert.equal(fixture.attempts(), 1);
    }
  for (const alias of ["query", "unreadQuery", "starredQuery"] as const) {
    const bodies = frames();
    delete bodies[alias].total;
    await assert.rejects(
      pageClient(bodies).value.getMailboxPage(actor, session, account, folder, 3),
      invalidResponse,
    );
  }
});

test("all three page Email Gets and derived Thread Get require complete disjoint selected partitions", async () => {
  for (const alias of ["emails", "unread", "starred", "threads"] as const) {
    const bodies = frames();
    bodies[alias].notFound = [];
    const rows = bodies[alias].list;
    assert(Array.isArray(rows));
    rows.pop();
    await assert.rejects(
      pageClient(bodies).value.getMailboxPage(actor, session, account, folder, 3),
      invalidResponse,
    );
    const extra = frames();
    const list = extra[alias].list;
    assert(Array.isArray(list));
    list.push(
      alias === "emails"
        ? summary(foreign, threadA)
        : alias === "threads"
          ? { id: foreign, emailIds: [] }
          : { id: foreign, threadId: threadA },
    );
    await assert.rejects(
      pageClient(extra).value.getMailboxPage(actor, session, account, folder, 3),
      invalidResponse,
    );
    const overlap = frames();
    const items = overlap[alias].list;
    assert(Array.isArray(items));
    const item = items[0];
    assert(item && typeof item === "object" && !Array.isArray(item));
    overlap[alias].notFound = [item.id ?? "missing"];
    await assert.rejects(
      pageClient(overlap).value.getMailboxPage(actor, session, account, folder, 3),
      invalidResponse,
    );
  }
});

test("page main and status summaries require canonical thread IDs before deriving flags or requests", async () => {
  for (const alias of ["emails", "unread", "starred"] as const) {
    const bodies = frames();
    const rows = bodies[alias].list;
    assert(Array.isArray(rows));
    const row = rows[0];
    assert(row && typeof row === "object" && !Array.isArray(row));
    row.threadId = folder.toUpperCase();
    await assert.rejects(
      pageClient(bodies).value.getMailboxPage(actor, session, account, folder, 3),
      invalidResponse,
    );
  }
});

test("empty and zero-limit pages retain valid independent metadata without fabricated MIME fields", async () => {
  for (const limit of [0, 3]) {
    const bodies = frames();
    for (const alias of ["query", "unreadQuery", "starredQuery"] as const) {
      bodies[alias].ids = [];
      bodies[alias].limit = limit;
    }
    for (const alias of ["emails", "threads", "unread", "starred"] as const) {
      bodies[alias].list = [];
      bodies[alias].notFound = [];
    }
    const result = await pageClient(bodies).value.getMailboxPage(
      actor,
      session,
      account,
      folder,
      limit,
    );
    assert.deepEqual(result.list, []);
    assert.deepEqual(result.flags, {});
  }
});

test("missing or failed page aliases surface safe errors without a second request", async () => {
  for (const alias of aliases) {
    const absent = pageClient(frames(), alias);
    await assert.rejects(
      absent.value.getMailboxPage(actor, session, account, folder, 3),
      invalidResponse,
    );
    assert.equal(absent.attempts(), 1);
    const denied = pageClient(frames(), undefined, alias);
    await assert.rejects(
      denied.value.getMailboxPage(actor, session, account, folder, 3),
      (error) =>
        error instanceof EngineError &&
        error.code === "forbidden" &&
        !error.message.includes("PRIVATE"),
    );
    assert.equal(denied.attempts(), 1);
  }
});
