import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { generateKeyPair } from "jose";
import { createEngineClient, EngineError, JMAP_CORE, JMAP_MAIL, JMAP_PREVIEW } from "../src/index";
import { partBlobId } from "../src/mime";
import { createParseClient, type ParsedEmail, type ParseOptions } from "../src/parse";
import type { JmapResponse, JmapSession, Json } from "../src/types";

const accountId = randomUUID(),
  origin = randomUUID();
const actor = {
  tenantId: randomUUID(),
  authIssuer: "https://auth.example.invalid",
  authSubject: "alice",
};
const source = `u_${origin}`,
  missing = `u_${randomUUID()}`,
  broken = `u_${randomUUID()}`;
const session = {
  capabilities: {
    [JMAP_CORE]: {},
    [JMAP_PREVIEW]: {
      supportedMethods: ["Email/parse"],
      features: { emailParse: true },
    },
  },
} as unknown as JmapSession;
const failure = (code: string, status?: number) => new EngineError(code, status);
function message(blobId = source, child = `d1_u_${origin}_1`): ParsedEmail {
  const part = {
    partId: "1",
    blobId: child,
    type: "text/plain",
    size: 0,
    name: null,
    charset: "utf-8",
    disposition: null,
    cid: null,
    language: null,
    location: null,
    subParts: null,
  };
  return {
    id: null,
    blobId,
    threadId: null,
    mailboxIds: null,
    keywords: null,
    receivedAt: null,
    size: 0,
    subject: "Attached café",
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
    bodyStructure: part,
    textBody: [part],
    htmlBody: [],
    attachments: [],
    bodyValues: {},
  };
}
function result(body: unknown): JmapResponse {
  return {
    sessionState: "session",
    methodResponses: [["Email/parse", body as Record<string, Json>, "parse"]],
  };
}
const response = (value = message()) => ({
  accountId,
  parsed: { [value.blobId]: value },
  notParsable: null,
  notFound: null,
});
const invalidResponse = (error: unknown) =>
  error instanceof EngineError && error.code === "invalidResponse";

test("parse requests an explicit complete read projection and retains the unique-input partition", async () => {
  const options = { fetchTextBodyValues: true, maxBodyValueBytes: 1_000_000 };
  const client = createParseClient(async (who, current, calls) => {
    assert.equal(who, actor);
    assert.equal(current, session);
    const request = calls[0];
    assert(request);
    assert.equal(request[0], "Email/parse");
    assert.deepEqual(request[1].blobIds, [source, missing, source, broken]);
    assert.equal(request[1].maxBodyValueBytes, 1_000_000);
    assert((request[1].properties as string[]).includes("id"));
    assert((request[1].properties as string[]).includes("bodyStructure"));
    assert(!(request[1].properties as string[]).includes("headers"));
    assert((request[1].bodyProperties as string[]).includes("subParts"));
    const value = message();
    value.bodyValues = { "1": { value: "", isTruncated: false, isEncodingProblem: false } };
    return result({
      ...response(value),
      notParsable: [broken],
      notFound: [missing],
      description: "PRIVATE",
    });
  }, failure);
  const before = JSON.stringify(options);
  const parsed = await client.parseMessages(
    actor,
    session,
    accountId,
    [source, missing, source, broken],
    options,
  );
  assert.equal(JSON.stringify(options), before);
  assert.equal(parsed.parsed?.[source]?.id, null);
  assert.equal(parsed.parsed?.[source]?.mailboxIds, null);
  assert.equal(parsed.parsed?.[source]?.threadId, null);
  assert.equal(parsed.parsed?.[source]?.size, 0);
  assert.deepEqual(parsed.notParsable, [broken]);
  assert.deepEqual(parsed.notFound, [missing]);
  assert(!JSON.stringify(parsed).includes("PRIVATE"));
});

test("parsed descendants remain bound to raw, upload, Email-part and nested origins", async () => {
  for (const [input, child] of [
    [`e_${origin}`, `p_${origin}_1`],
    [source, `d1_u_${origin}_1`],
    [`p_${origin}_1_2`, `d1_e_${origin}_1_2_m_1`],
    [`d1_e_${origin}_1_2_m_1_3`, `d1_e_${origin}_1_2_m_1_3_m_1`],
    [`d1_u_${origin}_1_2`, `d1_u_${origin}_1_2_m_1`],
  ]) {
    assert(input && child);
    const client = createParseClient(async () => result(response(message(input, child))), failure);
    const parsed = await client.parseMessages(actor, session, accountId, [input]);
    assert.equal(parsed.parsed?.[input]?.bodyStructure.blobId, child);
  }
  const wrong = createParseClient(
    async () => result(response(message(source, `d1_u_${randomUUID()}_1`))),
    failure,
  );
  await assert.rejects(wrong.parseMessages(actor, session, accountId, [source]), invalidResponse);
  const unknown = createParseClient(
    async () =>
      result({ accountId, parsed: null, notParsable: null, notFound: ["unknown-source"] }),
    failure,
  );
  assert.deepEqual(
    (await unknown.parseMessages(actor, session, accountId, ["unknown-source"])).notFound,
    ["unknown-source"],
  );
  const invented = createParseClient(
    async () => result(response(message("unknown-source", `p_${origin}_1`))),
    failure,
  );
  await assert.rejects(
    invented.parseMessages(actor, session, accountId, ["unknown-source"]),
    invalidResponse,
  );
});

test("parse rejects account, origin, null-metadata and outcome-partition violations", async () => {
  const cases = [
    { ...response(), accountId: randomUUID() },
    { ...response(), parsed: { [source]: { ...message(), id: randomUUID() } } },
    { ...response(), parsed: { [source]: { ...message(), mailboxIds: {} } } },
    { ...response(), parsed: { [source]: message(missing) } },
    response(message(source, `d1_u_${origin}_1_m_1`)),
    {
      ...response(),
      parsed: {
        [source]: { ...message(), bodyStructure: { ...message().bodyStructure, partId: "1_1" } },
      },
    },
    { ...response(), notFound: [source] },
    { ...response(), notParsable: [broken] },
    { ...response(), parsed: null },
    { ...response(), notFound: [] },
    { accountId, parsed: {}, notFound: null, notParsable: null },
    { accountId, parsed: null, notFound: [broken, missing], notParsable: null },
    response(message("unknown-source", `p_${origin}_1`)),
  ];
  for (const body of cases) {
    const client = createParseClient(async () => result(body), failure);
    await assert.rejects(
      client.parseMessages(
        actor,
        session,
        accountId,
        body.notFound?.length === 2 ? [missing, broken] : [source],
      ),
      invalidResponse,
    );
  }
});

test("parse ordered headers are opt-in and all requested part projections must be present", async () => {
  const headers = [
    { name: "X-Test", value: "first" },
    { name: "X-Test", value: "second" },
  ];
  const value = message();
  value.headers = headers;
  value.bodyStructure.headers = headers;
  const part = value.textBody[0];
  assert(part);
  part.headers = headers;
  const client = createParseClient(async (_who, _current, calls) => {
    const request = calls[0];
    assert(request);
    assert((request[1].properties as string[]).includes("headers"));
    assert((request[1].bodyProperties as string[]).includes("headers"));
    return result(response(value));
  }, failure);
  const parsed = await client.parseMessages(actor, session, accountId, [source], {
    includeHeaders: true,
  });
  assert.deepEqual(parsed.parsed?.[source]?.headers, headers);
  const minimal = createParseClient(async () => result(response(value)), failure);
  const omitted = (await minimal.parseMessages(actor, session, accountId, [source])).parsed?.[
    source
  ];
  assert.equal(omitted?.headers, undefined);
  assert.equal(omitted?.bodyStructure.headers, undefined);
  for (const malformed of [
    message(),
    { ...value, bodyStructure: { ...value.bodyStructure, headers: undefined } },
  ]) {
    const bad = createParseClient(async () => result(response(malformed)), failure);
    await assert.rejects(
      bad.parseMessages(actor, session, accountId, [source], { includeHeaders: true }),
      invalidResponse,
    );
  }
});

test("parse validates inputs and discovery before transport, and keeps method errors finite", async () => {
  let attempts = 0;
  const client = createParseClient(async () => {
    attempts++;
    return result({ accountId, parsed: null, notFound: null, notParsable: null });
  }, failure);
  for (const fields of [
    { fetchAllBodyValues: null },
    { maxBodyValueBytes: -1 },
    { maxBodyValueBytes: Number.MAX_SAFE_INTEGER + 1 },
    { properties: [] },
  ])
    await assert.rejects(
      client.parseMessages(actor, session, accountId, [], fields as ParseOptions),
    );
  await assert.rejects(client.parseMessages(actor, session, accountId, Array(101).fill(source)));
  await assert.rejects(
    client.parseMessages(actor, { ...session, capabilities: { [JMAP_CORE]: {} } }, accountId, []),
    (error) => error instanceof EngineError && error.code === "unsupportedCapability",
  );
  assert.equal(attempts, 0);
  assert.equal((await client.parseMessages(actor, session, accountId, [])).parsed, null);
  assert.equal(attempts, 1);
  for (const code of ["tooLarge", "serverFail", "PRIVATE PROVIDER ERROR"]) {
    const errors = createParseClient(
      async () => ({
        sessionState: "s",
        methodResponses: [["error", { type: code, description: "PRIVATE" }, "parse"]],
      }),
      failure,
    );
    await assert.rejects(
      errors.parseMessages(
        actor,
        { ...session, capabilities: { [JMAP_CORE]: {}, [JMAP_MAIL]: {} } },
        accountId,
        [source],
      ),
      (error) =>
        error instanceof EngineError &&
        !error.message.includes("PRIVATE") &&
        error.code ===
          (code === "serverFail" ? "unavailable" : code === "tooLarge" ? code : "rejected"),
    );
  }
});

test("derived blob grammar bounds each root, total path depth and explicit message boundaries", () => {
  const valid = [
    `p_${origin}_1_512`,
    `d1_e_${origin}_1_2_m_1_3`,
    `d1_u_${origin}_1`,
    `d1_u_${origin}_${Array(9).fill("1").join("_m_")}`,
    `d1_e_${origin}_1_m_1${"_1".repeat(29)}`,
  ];
  for (const id of valid) assert(partBlobId.safeParse(id).success, id);
  for (const id of [
    `d1_e_${origin}_1`,
    `p_${origin}_1_m_1`,
    `d1_u_${origin}_1_m_`,
    `d1_u_${origin}_1_m_m_1`,
    `d1_u_${origin}_1_m_2`,
    `d1_u_${origin}_01`,
    `d1_u_${origin}_1_513`,
    `d1_u_${origin.replaceAll("-", "")}_1`,
    `d1_u_${origin}_${Array(10).fill("1").join("_m_")}`,
    `d1_e_${origin}_1_m_1${"_1".repeat(30)}`,
    `d1_u_${origin}_1_0`,
  ])
    assert.equal(partBlobId.safeParse(id).success, false, id);
});

test("derived downloads require parse support and retain authenticated bounded transfer", async () => {
  const keys = await generateKeyPair("EdDSA");
  let attempts = 0;
  const child = `d1_u_${origin}_1`;
  const client = createEngineClient({
    baseUrl: "http://127.0.0.1:43870",
    allowLoopbackHttp: true,
    management: { kid: "m", key: keys.privateKey },
    delegation: { kid: "d", key: keys.privateKey },
    fetch: async (input, init) => {
      attempts++;
      assert(new Headers(init?.headers).get("authorization")?.startsWith("Bearer "));
      assert.equal(init?.redirect, "error");
      assert.equal(init?.cache, "no-store");
      assert(new URL(String(input)).pathname.includes(child));
      return new Response(Uint8Array.from([0, 255]));
    },
  });
  const current = {
    ...session,
    downloadUrl: "http://127.0.0.1:43870/download/{accountId}/{blobId}/{name}?type={type}",
    capabilities: { [JMAP_CORE]: {}, [JMAP_PREVIEW]: { features: { attachmentDownload: true } } },
  };
  await assert.rejects(
    client.mail.downloadPart(actor, current, accountId, child, {
      name: "attached.bin",
      type: "application/octet-stream",
    }),
    (error) => error instanceof EngineError && error.code === "unsupportedCapability",
  );
  assert.equal(attempts, 0);
  const enabled = {
    ...current,
    capabilities: {
      [JMAP_CORE]: {},
      [JMAP_PREVIEW]: { features: { attachmentDownload: true, emailParse: true } },
    },
  };
  const downloaded = await client.mail.downloadPart(actor, enabled, accountId, child, {
    name: "attached.bin",
    type: "application/octet-stream",
  });
  assert.deepEqual(Buffer.from(await downloaded.arrayBuffer()), Buffer.from([0, 255]));
  assert.equal(attempts, 1);
});
