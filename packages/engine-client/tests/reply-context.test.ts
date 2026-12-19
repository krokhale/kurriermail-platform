import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { requestCapabilities } from "../src/capabilities";
import { EngineError } from "../src/index";
import { createMailClient } from "../src/mail";
import { createReplyContextClient } from "../src/reply-context";
import { createSubmissionClient, type DraftInput } from "../src/submission";
import {
  JMAP_CORE,
  JMAP_MAIL,
  JMAP_PREVIEW,
  type JmapSession,
  type Json,
  type MethodCall,
} from "../src/types";

const actor = {
  tenantId: randomUUID(),
  authIssuer: "https://auth.example.invalid",
  authSubject: "alice",
};
const accountId = randomUUID(),
  parentEmailId = randomUUID(),
  draftId = randomUUID();
const legacy = {
  capabilities: {
    [JMAP_CORE]: {},
    [JMAP_PREVIEW]: { supportedMethods: ["Email/get", "Email/set", "Email/prepareReply"] },
  },
} as unknown as JmapSession;
const session: JmapSession = {
  ...legacy,
  capabilities: {
    [JMAP_CORE]: {},
    [JMAP_PREVIEW]: {
      supportedMethods: ["Email/get", "Email/set", "Email/prepareReply"],
      features: { replyParentContext: true },
    },
  },
};
const failure = (code: string, status?: number) => new EngineError(code, status);
const prepared = {
  accountId,
  emailId: parentEmailId,
  to: [],
  cc: [],
  subject: "Re: café",
  inReplyTo: [],
  references: [],
};
const draft: DraftInput = {
  mutationId: randomUUID(),
  draftsId: randomUUID(),
  identityId: randomUUID(),
  from: { email: "alice@example.invalid" },
  to: [],
  subject: "Re: café",
  body: "Draft",
  inReplyTo: [],
  references: [],
};
const response = (name: string, value: Record<string, Json>) => ({
  sessionState: "state",
  methodResponses: [[name, value, "request"]] as MethodCall[],
});

test("prepared replies map the bounded vendor context while old omission retains exact legacy shape", async () => {
  for (const context of [null, { parentEmailId }]) {
    const mail = createMailClient(
      async () => response("Email/prepareReply", { ...prepared, kurrierReplyContext: context }),
      failure,
    );
    assert.deepEqual(await mail.prepareReply(actor, session, accountId, parentEmailId), {
      ...prepared,
      replyContext: context,
    });
  }
  const mail = createMailClient(async () => response("Email/prepareReply", prepared), failure);
  assert.deepEqual(await mail.prepareReply(actor, legacy, accountId, parentEmailId), prepared);
});

test("prepared context rejects missing advertised values, hidden internal facts and another parent ID", async () => {
  const values: Record<string, Json>[] = [
    prepared,
    { ...prepared, kurrierReplyContext: { parentEmailId: randomUUID() } },
    { ...prepared, kurrierReplyContext: { parentEmailId, parentThreadId: randomUUID() } },
  ];
  for (const value of values) {
    await assert.rejects(
      createMailClient(async () => response("Email/prepareReply", value), failure).prepareReply(
        actor,
        session,
        accountId,
        parentEmailId,
      ),
      (error) => error instanceof EngineError && error.code === "invalidResponse",
    );
  }
  await assert.rejects(
    createMailClient(
      async () => response("Email/prepareReply", { ...prepared, kurrierReplyContext: null }),
      failure,
    ).prepareReply(actor, legacy, accountId, parentEmailId),
    (error) => error instanceof EngineError && error.code === "invalidResponse",
  );
});

test("draft save preserves context object, explicit null and omission in the original request without retry", async () => {
  for (const context of [undefined, null, { parentEmailId }]) {
    let calls = 0;
    const client = createSubmissionClient(async (_actor, _session, requests) => {
      calls++;
      const args = requests[0]?.[1];
      assert(args?.create && typeof args.create === "object" && !Array.isArray(args.create));
      const item = args.create.item;
      assert(item && typeof item === "object" && !Array.isArray(item));
      assert.equal(Object.hasOwn(item, "kurrierReplyContext"), context !== undefined);
      if (context !== undefined) assert.deepEqual(item.kurrierReplyContext, context);
      assert.equal(args.kurrierClientMutationId, draft.mutationId);
      assert.equal(args.kurrierReplaceDraftId, draftId);
      assert.equal(args.ifInState, "frozen");
      return response("Email/set", { created: { item: { id: draftId } }, newState: "after" });
    }, failure);
    assert.equal(
      (
        await client.saveDraft(actor, context === undefined ? legacy : session, accountId, {
          ...draft,
          replaceId: draftId,
          ifInState: "frozen",
          ...(context === undefined ? {} : { replyContext: context }),
        })
      ).id,
      draftId,
    );
    assert.equal(calls, 1);
  }
});

test("explicit context including null requires feature support and malformed context never reaches transport", async () => {
  let attempts = 0;
  const client = createSubmissionClient(async () => {
    attempts++;
    throw Error("Unexpected call");
  }, failure);
  for (const replyContext of [null, { parentEmailId }])
    await assert.rejects(
      client.saveDraft(actor, legacy, accountId, { ...draft, replyContext }),
      (error) => error instanceof EngineError && error.code === "unsupportedCapability",
    );
  for (const replyContext of [
    {},
    { parentEmailId: "bad" },
    { parentEmailId, threadId: randomUUID() },
  ])
    await assert.rejects(
      client.saveDraft(actor, session, accountId, { ...draft, replyContext } as DraftInput),
    );
  await assert.rejects(
    createReplyContextClient(async () => {
      attempts++;
      throw Error("Unexpected call");
    }, failure).getDraftReplyContext(actor, legacy, accountId, draftId),
    (error) => error instanceof EngineError && error.code === "unsupportedCapability",
  );
  assert.equal(attempts, 0);
});

test("draft context reload is explicit metadata-only, account/ID-bound and retains null versus missing Email", async () => {
  for (const context of [null, { parentEmailId }]) {
    const client = createReplyContextClient(async (_actor, _session, calls) => {
      assert.deepEqual(calls, [
        [
          "Email/get",
          { accountId, ids: [draftId], properties: ["id", "kurrierReplyContext"] },
          "request",
        ],
      ]);
      return response("Email/get", {
        accountId,
        state: "state",
        list: [{ id: draftId, kurrierReplyContext: context }],
        notFound: [],
      });
    }, failure);
    assert.deepEqual(await client.getDraftReplyContext(actor, session, accountId, draftId), {
      accountId,
      state: "state",
      list: [{ id: draftId, replyContext: context }],
      notFound: [],
    });
  }
  assert.deepEqual(
    await createReplyContextClient(
      async () =>
        response("Email/get", { accountId, state: "state", list: [], notFound: [draftId] }),
      failure,
    ).getDraftReplyContext(actor, session, accountId, draftId),
    { accountId, state: "state", list: [], notFound: [draftId] },
  );
});

test("context reload rejects incomplete, foreign, duplicate or overdisclosing metadata responses", async () => {
  const good = {
    accountId,
    state: "state",
    list: [{ id: draftId, kurrierReplyContext: { parentEmailId } }],
    notFound: [],
  };
  for (const value of [
    { ...good, accountId: randomUUID() },
    { ...good, list: [] },
    { ...good, notFound: [draftId] },
    { ...good, list: [{ id: randomUUID(), kurrierReplyContext: null }] },
    { ...good, list: [...good.list, ...good.list] },
    { ...good, list: [{ id: draftId }] },
    {
      ...good,
      list: [{ id: draftId, kurrierReplyContext: { parentEmailId, parentBlobHash: "PRIVATE" } }],
    },
  ])
    await assert.rejects(
      createReplyContextClient(
        async () => response("Email/get", value),
        failure,
      ).getDraftReplyContext(actor, session, accountId, draftId),
      (error) => error instanceof EngineError && error.code === "invalidResponse",
    );
});

test("vendor reads and per-created-Email null/object fields declare preview even beside standard Mail", () => {
  const both = { ...session, capabilities: { ...session.capabilities, [JMAP_MAIL]: {} } };
  for (const call of [
    ["Email/get", { accountId, ids: [draftId], properties: ["id", "kurrierReplyContext"] }, "get"],
    ["Email/set", { accountId, create: { item: { kurrierReplyContext: null } } }, "null"],
    [
      "Email/set",
      { accountId, create: { item: { kurrierReplyContext: { parentEmailId } } } },
      "object",
    ],
  ] as MethodCall[]) {
    assert.deepEqual(
      requestCapabilities(both, [call], () => failure("unsupportedCapability")),
      [JMAP_CORE, JMAP_MAIL, JMAP_PREVIEW],
    );
    assert.throws(() =>
      requestCapabilities(
        { ...legacy, capabilities: { ...legacy.capabilities, [JMAP_MAIL]: {} } },
        [call],
        () => failure("unsupportedCapability"),
      ),
    );
  }
  assert.deepEqual(
    requestCapabilities(
      { ...legacy, capabilities: { ...legacy.capabilities, [JMAP_MAIL]: {} } },
      [["Email/set", { accountId, create: { item: {} } }, "old"]],
      () => failure("unsupportedCapability"),
    ),
    [JMAP_CORE, JMAP_MAIL],
  );
});

test("invalidReplyContext is a finite item rejection without diagnostics or automatic retry", async () => {
  let attempts = 0;
  const client = createSubmissionClient(async () => {
    attempts++;
    return response("Email/set", {
      notCreated: { item: { type: "invalidReplyContext", description: "PRIVATE" } },
    });
  }, failure);
  await assert.rejects(
    client.saveDraft(actor, session, accountId, { ...draft, replyContext: { parentEmailId } }),
    (error) =>
      error instanceof EngineError &&
      error.code === "invalidReplyContext" &&
      error.status === 400 &&
      !error.message.includes("PRIVATE"),
  );
  assert.equal(attempts, 1);
});
