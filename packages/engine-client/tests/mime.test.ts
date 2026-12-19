import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { generateKeyPair } from "jose";
import { createEngineClient, EngineError, JMAP_CORE, JMAP_PREVIEW } from "../src/index";
import { createMailClient } from "../src/mail";
import { bodyStructure } from "../src/mime";
import type { JmapSession } from "../src/types";

const accountId = randomUUID(),
  emailId = randomUUID();
const actor = {
  tenantId: randomUUID(),
  authIssuer: "https://auth.example.invalid",
  authSubject: "alice",
};
const leaf = {
  partId: "1.2",
  blobId: `p_${emailId}_1_2`,
  size: 0,
  name: "notes · café.txt",
  type: "text/plain",
  charset: "utf-8",
  disposition: "attachment",
  cid: null,
  language: ["en"],
  location: null,
  subParts: null,
};
const tree = {
  ...leaf,
  partId: null,
  blobId: null,
  type: "multipart/mixed",
  name: null,
  subParts: [leaf],
};
const failure = (code: string, status?: number) => new EngineError(code, status);

test("MIME structure requests preserve full recursive projection and optional ordered headers", async () => {
  const client = createMailClient(async (_actor, _session, calls) => {
    const request = calls[0];
    assert(request);
    assert.deepEqual(request[1].properties, ["id", "bodyStructure"]);
    assert.deepEqual(request[1].ids, [emailId]);
    assert((request[1].bodyProperties as string[]).includes("subParts"));
    assert((request[1].bodyProperties as string[]).includes("headers"));
    return {
      sessionState: "s",
      methodResponses: [
        [
          "Email/get",
          {
            accountId,
            state: "e",
            list: [
              {
                id: emailId,
                bodyStructure: {
                  ...tree,
                  headers: [
                    { name: "X-Test", value: "first" },
                    { name: "X-Test", value: "second" },
                  ],
                },
              },
            ],
            notFound: [],
          },
          "request",
        ],
      ],
    };
  }, failure);
  const result = await client.getMessageStructure(
    actor,
    {
      capabilities: { [JMAP_PREVIEW]: { features: { mimeStructure: true } } },
    } as unknown as JmapSession,
    accountId,
    emailId,
    true,
  );
  assert.equal(result.list[0]?.bodyStructure.subParts?.[0]?.size, 0);
  assert.deepEqual(
    result.list[0]?.bodyStructure.headers?.map((h) => h.value),
    ["first", "second"],
  );
  assert.equal(result.list[0]?.bodyStructure.subParts?.[0]?.blobId, leaf.blobId);
});

test("MIME response validation rejects excessive trees and malformed leaf metadata before recursive parsing", () => {
  let deep: unknown = leaf;
  for (let i = 0; i < 30; i++) deep = { ...tree, subParts: [deep] };
  assert(bodyStructure.safeParse(deep).success);
  deep = { ...tree, subParts: [deep] };
  for (const invalid of [
    deep,
    { ...tree, subParts: Array.from({ length: 512 }, () => leaf) },
    { ...leaf, blobId: `p_${emailId}_01` },
    { ...leaf, type: "text/plain\r\nx:test" },
  ])
    assert.equal(bodyStructure.safeParse(invalid).success, false);
  assert(bodyStructure.safeParse(tree).success);
});

test("part download keeps credentials server-side, encodes metadata and rejects unsafe inputs without a request", async () => {
  const keys = await generateKeyPair("EdDSA");
  let calls = 0;
  const client = createEngineClient({
    baseUrl: "http://127.0.0.1:43870",
    allowLoopbackHttp: true,
    management: { kid: "m", key: keys.privateKey },
    delegation: { kid: "d", key: keys.privateKey },
    fetch: async (input, init) => {
      calls++;
      const url = new URL(String(input));
      assert.equal(url.searchParams.get("name"), leaf.name);
      assert.equal(url.searchParams.get("type"), leaf.type);
      assert(new Headers(init?.headers).get("authorization")?.startsWith("Bearer "));
      assert.equal(init?.redirect, "error");
      assert.equal(init?.cache, "no-store");
      return new Response(Uint8Array.from([0, 1, 2, 255]), {
        headers: { "content-type": "application/octet-stream" },
      });
    },
  });
  const session = {
    capabilities: {
      [JMAP_CORE]: {},
      [JMAP_PREVIEW]: { features: { download: true, attachmentDownload: true } },
    },
    downloadUrl:
      "http://127.0.0.1:43870/jmap/download/{accountId}/{blobId}?name={name}&type={type}",
  } as unknown as JmapSession;
  const response = await client.mail.downloadPart(actor, session, accountId, leaf.blobId, {
    name: leaf.name,
    type: leaf.type,
  });
  assert.deepEqual(new Uint8Array(await response.arrayBuffer()), Uint8Array.from([0, 1, 2, 255]));
  for (const [blobId, metadata] of [
    [`p_${emailId}_01`, { name: leaf.name, type: leaf.type }],
    [leaf.blobId, { name: "evil\r\nX-Test:value", type: leaf.type }],
    [leaf.blobId, { name: leaf.name, type: "text/html; charset=utf-8" }],
  ] as const)
    await assert.rejects(client.mail.downloadPart(actor, session, accountId, blobId, metadata));
  await assert.rejects(
    client.mail.downloadPart(
      actor,
      { ...session, capabilities: { [JMAP_CORE]: {} } },
      accountId,
      leaf.blobId,
      { name: leaf.name, type: leaf.type },
    ),
    (e) => e instanceof EngineError && e.code === "unsupportedCapability",
  );
  await assert.rejects(
    client.mail.downloadPart(
      actor,
      { ...session, downloadUrl: "https://other.example.invalid/{blobId}" },
      accountId,
      leaf.blobId,
      { name: leaf.name, type: leaf.type },
    ),
    (e) => e instanceof EngineError && e.code === "invalidDestination",
  );
  assert.equal(calls, 1);
});

test("summary reads keep MIME payloads out of list and conversation requests", async () => {
  let requests = 0;
  const client = createMailClient(async (_actor, _session, calls) => {
    requests++;
    const request = calls[0];
    assert(request);
    const fields = request[1].properties as string[];
    assert(fields.includes("subject") && fields.includes("hasAttachment"));
    assert(
      !fields.some((field) =>
        ["bodyStructure", "textBody", "htmlBody", "attachments", "bodyValues"].includes(field),
      ),
    );
    return {
      sessionState: "s",
      methodResponses: [
        [
          "Email/get",
          {
            accountId,
            state: "e",
            list: [
              {
                id: emailId,
                blobId: `e_${emailId}`,
                threadId: randomUUID(),
                mailboxIds: {},
                keywords: {},
                size: 12,
                receivedAt: "2026-12-18T12:00:00Z",
                subject: "Metadata only",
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
                hasAttachment: true,
              },
            ],
            notFound: [],
          },
          "request",
        ],
      ],
    };
  }, failure);
  const result = await client.getMessageSummaries(actor, {} as JmapSession, accountId, [emailId]);
  assert.equal(result.list[0]?.subject, "Metadata only");
  assert.equal(Object.hasOwn(result.list[0] ?? {}, "attachments"), false);
  assert.equal(requests, 1);
});
