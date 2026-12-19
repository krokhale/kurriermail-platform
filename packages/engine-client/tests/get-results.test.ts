import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError } from "../src/index";
import { createMailClient } from "../src/mail";
import type { Call } from "../src/method";
import { JMAP_PREVIEW, type JmapSession, type Json } from "../src/types";

const accountId = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const first = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const second = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const missing = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
const foreign = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee";
const actor = {
  tenantId: randomUUID(),
  authIssuer: "https://auth.example.invalid",
  authSubject: "a",
};
const session: JmapSession = {
  capabilities: { [JMAP_PREVIEW]: { features: { mimeStructure: true } } },
  accounts: {},
  primaryAccounts: {},
  username: "a",
  apiUrl: "https://engine.example.invalid/jmap",
  uploadUrl: "unused",
  downloadUrl: "unused",
  eventSourceUrl: "unused",
  state: "s",
};
const failure = (code: string, status?: number) => new EngineError(code, status);
type Client = ReturnType<typeof createMailClient>;
type Result = { accountId: string; state: string; list: { id: string }[]; notFound: string[] };
const mailbox = (id: string): Record<string, Json> => ({
  id,
  name: "Inbox",
  role: "inbox",
  parentId: null,
  sortOrder: 0,
  totalEmails: 0,
  unreadEmails: 0,
  totalThreads: 0,
  unreadThreads: 0,
  isSubscribed: true,
  myRights: { mayReadItems: true },
});
const email = (id: string): Record<string, Json> => ({
  id,
  blobId: `e_${id}`,
  threadId: first,
  mailboxIds: {},
  keywords: {},
  size: 0,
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
  textBody: [],
  htmlBody: [],
  attachments: [],
  bodyValues: {},
});
const readers: {
  name: string;
  method: string;
  object: (id: string) => Record<string, Json>;
  invoke: (client: Client, ids: string[], account?: string) => Promise<Result>;
}[] = [
  {
    name: "mailboxes",
    method: "Mailbox/get",
    object: mailbox,
    invoke: (c, ids, account = accountId) => c.getMailboxes(actor, session, account, ids),
  },
  {
    name: "threads",
    method: "Thread/get",
    object: (id) => ({ id, emailIds: [first] }),
    invoke: (c, ids, account = accountId) => c.getThreads(actor, session, account, ids),
  },
  {
    name: "summaries",
    method: "Email/get",
    object: email,
    invoke: (c, ids, account = accountId) => c.getMessageSummaries(actor, session, account, ids),
  },
  {
    name: "messages",
    method: "Email/get",
    object: email,
    invoke: (c, ids, account = accountId) => c.getMessages(actor, session, account, ids),
  },
];
function reply(method: string, value: Record<string, Json>): Call {
  return async () => ({ sessionState: "s", methodResponses: [[method, value, "request"]] });
}
const invalidResponse = (error: unknown) =>
  error instanceof EngineError && error.code === "invalidResponse";

test("typed Gets deduplicate frozen inputs before transport and bind shuffled complete outcomes", async () => {
  for (const reader of readers) {
    let calls = 0;
    const input = [second, first, second, missing];
    Object.freeze(input);
    const client = createMailClient(async (_actor, _session, methods) => {
      calls++;
      assert.equal(methods[0]?.[0], reader.method);
      assert.deepEqual(methods[0]?.[1].ids, [second, first, missing]);
      return reply(reader.method, {
        accountId,
        state: "current",
        list: [reader.object(first), reader.object(second)],
        notFound: [missing],
      })(_actor, _session, methods);
    }, failure);
    const result = await reader.invoke(client, input);
    assert.equal(result.state, "current");
    assert.deepEqual(
      result.list.map((item) => item.id),
      [first, second],
    );
    assert.deepEqual(result.notFound, [missing]);
    assert.deepEqual(input, [second, first, second, missing]);
    assert.equal(calls, 1);
  }
});

test("typed Gets reject missing, foreign, duplicate and overlapping response IDs without retries", async () => {
  for (const reader of readers) {
    const valid = { accountId, state: "s", list: [reader.object(first)], notFound: [missing] };
    const bad = [
      { ...valid, accountId: foreign },
      { ...valid, list: [] },
      { ...valid, list: [reader.object(foreign)] },
      { ...valid, list: [reader.object(first), reader.object(first)] },
      { ...valid, notFound: [missing, missing] },
      { ...valid, notFound: [first, missing] },
      { ...valid, notFound: [foreign] },
    ];
    for (const value of bad) {
      let calls = 0;
      const client = createMailClient(async (...args) => {
        calls++;
        return reply(reader.method, value)(...args);
      }, failure);
      await assert.rejects(reader.invoke(client, [first, missing]), invalidResponse, reader.name);
      assert.equal(calls, 1);
    }
  }
});

test("canonical UUID/count preflight preserves explicit-array signatures and runs before transport", async () => {
  for (const reader of readers) {
    let calls = 0;
    const client = createMailClient(async () => {
      calls++;
      throw Error("Unexpected transport");
    }, failure);
    const invalid = [
      [first.toUpperCase()],
      [first.replaceAll("-", "")],
      ["opaque_protocol_id"],
      Array.from({ length: 101 }, () => first),
    ];
    if (reader.name !== "mailboxes") invalid.push(null as unknown as string[]);
    for (const ids of invalid) await assert.rejects(reader.invoke(client, ids as string[]));
    await assert.rejects(reader.invoke(client, [first], accountId.toUpperCase()));
    assert.equal(calls, 0);
  }
});

test("empty explicit Gets still obtain current state and a complete empty response", async () => {
  for (const reader of readers) {
    let calls = 0;
    const client = createMailClient(async (_actor, _session, methods) => {
      calls++;
      assert.deepEqual(methods[0]?.[1].ids, []);
      return reply(reader.method, { accountId, state: "fresh", list: [], notFound: [] })(
        _actor,
        _session,
        methods,
      );
    }, failure);
    assert.deepEqual(await reader.invoke(client, []), {
      accountId,
      state: "fresh",
      list: [],
      notFound: [],
    });
    assert.equal(calls, 1);
  }
});

test("one hundred repeated targets remain valid and deduplicate only after the count check", async () => {
  for (const reader of readers) {
    let calls = 0;
    const client = createMailClient(async (_actor, _session, methods) => {
      calls++;
      assert.deepEqual(methods[0]?.[1].ids, [first]);
      return reply(reader.method, {
        accountId,
        state: "s",
        list: [reader.object(first)],
        notFound: [],
      })(_actor, _session, methods);
    }, failure);
    assert.equal(
      (
        await reader.invoke(
          client,
          Array.from({ length: 100 }, () => first),
        )
      ).list.length,
      1,
    );
    assert.equal(calls, 1);
  }
});

test("Mailbox null/all retains its signature and requires unique bounded results without notFound", async () => {
  const values = [
    { list: [mailbox(first), mailbox(first)], notFound: [] },
    { list: [mailbox(first)], notFound: [missing] },
    { list: Array.from({ length: 101 }, () => mailbox(randomUUID())), notFound: [] },
    { list: [mailbox(first.toUpperCase())], notFound: [] },
  ];
  for (const value of values)
    await assert.rejects(
      createMailClient(
        reply("Mailbox/get", { accountId, state: "s", ...value }),
        failure,
      ).getMailboxes(actor, session, accountId),
      invalidResponse,
    );
  const client = createMailClient(async (_actor, _session, methods) => {
    assert.equal(methods[0]?.[1].ids, null);
    return reply("Mailbox/get", { accountId, state: "s", list: [mailbox(first)], notFound: [] })(
      _actor,
      _session,
      methods,
    );
  }, failure);
  assert.equal((await client.getMailboxes(actor, session, accountId)).list[0]?.id, first);
});

test("one-message MIME structure requires exactly one found-or-missing outcome", async () => {
  const part = {
    partId: "1",
    blobId: `p_${first}_1`,
    size: 0,
    name: null,
    type: "text/plain",
    charset: "utf-8",
    disposition: null,
    cid: null,
    language: null,
    location: null,
    subParts: null,
  };
  const item = { id: first, bodyStructure: part };
  for (const value of [
    { list: [], notFound: [] },
    { list: [item], notFound: [first] },
    { list: [], notFound: [first, first] },
    { list: [{ ...item, id: foreign }], notFound: [] },
  ])
    await assert.rejects(
      createMailClient(
        reply("Email/get", { accountId, state: "s", ...value }),
        failure,
      ).getMessageStructure(actor, session, accountId, first),
      invalidResponse,
    );
  for (const value of [
    { list: [item], notFound: [] },
    { list: [], notFound: [first] },
  ]) {
    const result = await createMailClient(
      reply("Email/get", { accountId, state: "s", ...value }),
      failure,
    ).getMessageStructure(actor, session, accountId, first);
    assert.equal(result.list.length + result.notFound.length, 1);
  }
});

test("MIME structure uses the same canonical account and target preflight", async () => {
  let calls = 0;
  const client = createMailClient(async () => {
    calls++;
    throw Error("Unexpected transport");
  }, failure);
  for (const [account, emailId] of [
    [accountId.toUpperCase(), first],
    [accountId, first.toUpperCase()],
    [accountId, first.replaceAll("-", "")],
    [accountId, "opaque_protocol_id"],
  ]) {
    assert(account && emailId);
    await assert.rejects(client.getMessageStructure(actor, session, account, emailId));
  }
  assert.equal(calls, 0);
});

test("count-limit method errors remain finite non-retryable failures without diagnostics", async () => {
  for (const code of ["requestTooLarge", "tooManyIdentities", "tooManyObjects", "tooLarge"]) {
    let calls = 0;
    const client = createMailClient(async () => {
      calls++;
      return {
        sessionState: "s",
        methodResponses: [["error", { type: code, description: "PRIVATE" }, "request"]],
      };
    }, failure);
    await assert.rejects(
      client.getMailboxes(actor, session, accountId),
      (error) =>
        error instanceof EngineError &&
        error.code === code &&
        error.status === 400 &&
        !error.retryable &&
        !error.message.includes("PRIVATE"),
    );
    assert.equal(calls, 1);
  }
});
