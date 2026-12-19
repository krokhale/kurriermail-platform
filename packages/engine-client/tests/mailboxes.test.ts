import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { requestCapabilities } from "../src/capabilities";
import { EngineError } from "../src/index";
import { createMailboxClient, type MailboxSetInput } from "../src/mailboxes";
import type { Call } from "../src/method";
import { JMAP_CORE, JMAP_MAIL, JMAP_PREVIEW, type JmapSession, type Json } from "../src/types";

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
  apiUrl: "https://engine.example.invalid/jmap",
  uploadUrl: "https://engine.example.invalid/upload/{accountId}",
  downloadUrl: "https://engine.example.invalid/download/{accountId}/{blobId}/{name}",
  eventSourceUrl: "https://engine.example.invalid/events",
  state: "session",
};
const accountId = randomUUID(),
  existing = randomUUID(),
  missing = randomUUID(),
  first = randomUUID();
const failure = (code: string, status?: number) => new EngineError(code, status);
function outcome(fields: Record<string, Json> = {}) {
  return {
    accountId,
    oldState: "before",
    newState: "after",
    created: null,
    notCreated: null,
    updated: null,
    notUpdated: null,
    destroyed: null,
    notDestroyed: null,
    ...fields,
  };
}
function caller(
  result: Record<string, Json>,
  onCall: (calls: Parameters<Call>[2]) => void = () => {},
) {
  const call: Call = async (_actor, _session, calls) => {
    onCall(calls);
    return { sessionState: "session", methodResponses: [["Mailbox/set", result, "request"]] };
  };
  return createMailboxClient(call, failure);
}

test("mailbox mutations preserve frozen guards, local parent references and distinct partial outcomes", async () => {
  let attempts = 0;
  const result = outcome({
    created: { root: { id: first } },
    notCreated: {
      child: { type: "invalidProperties", properties: ["parentId"], description: "PRIVATE" },
    },
    notUpdated: { [existing]: { type: "forbidden", description: "PRIVATE" } },
    notDestroyed: { [missing]: { type: "mailboxHasEmail" } },
  });
  const input: MailboxSetInput = {
    ifInState: "before",
    create: { child: { name: "Child", parentId: "#root" }, root: { name: " Work " } },
    update: { [existing]: { parentId: "#root" } },
    destroy: [missing],
  };
  const value = await caller(result, (calls) => {
    attempts++;
    assert.deepEqual(calls, [["Mailbox/set", { accountId, ...input }, "request"]]);
  }).setMailboxes(actor, session, accountId, input);
  assert.equal(value.created?.root?.id, first);
  assert.equal(value.notCreated?.child?.type, "invalidProperties");
  assert.equal(value.notUpdated?.[existing]?.type, "forbidden");
  assert.equal(value.notDestroyed?.[missing]?.type, "mailboxHasEmail");
  assert(!JSON.stringify(value).includes("PRIVATE"));
  assert.equal(attempts, 1);
});

test("mailbox inputs reject unsupported writes, invalid UTF8 names and overlapping operations before transport", async () => {
  let attempts = 0;
  const client = createMailboxClient(async () => {
    attempts++;
    throw Error("Unexpected transport");
  }, failure);
  const invalid = [
    {},
    { ifInState: "" },
    { ifInState: "before", create: { x: { name: "é".repeat(91) } } },
    ...["", ".", "..", "bad/name", "bad\0name", "bad\u0085name", "\ud800"].map((name) => ({
      ifInState: "before",
      create: { x: { name } },
    })),
    { ifInState: "before", create: { x: { name: "Good", isSubscribed: false } } },
    { ifInState: "before", onDestroyRemoveEmails: true, destroy: [existing] },
    { ifInState: "before", destroy: [existing, existing] },
    { ifInState: "before", update: { [existing]: {} }, destroy: [existing] },
    { ifInState: "before", update: { "#new": { name: "Unsupported target reference" } } },
    {
      ifInState: "before",
      create: Object.fromEntries(
        Array.from({ length: 101 }, (_, n) => [String(n), { name: String(n) }]),
      ),
    },
  ];
  for (const values of invalid)
    await assert.rejects(client.setMailboxes(actor, session, accountId, values as MailboxSetInput));
  assert.equal(attempts, 0);
});

test("mailbox names count UTF8 bytes without trimming or Unicode normalization", async () => {
  const name = "é".repeat(90);
  const value = await caller(outcome({ created: { x: { id: first } } }), (calls) => {
    assert.deepEqual(calls[0]?.[1].create, { x: { name, parentId: null } });
  }).setMailboxes(actor, session, accountId, {
    ifInState: "before",
    create: { x: { name, parentId: null } },
  });
  assert.equal(value.created?.x?.id, first);
});

test("mailbox response binding rejects missing, duplicate, extra and cross-account results", async () => {
  const input: MailboxSetInput = {
    ifInState: "before",
    create: { a: { name: "A" }, b: { name: "B" } },
    update: { [existing]: {} },
    destroy: [missing],
  };
  const good = outcome({
    created: { a: { id: first }, b: { id: randomUUID() } },
    updated: { [existing]: null },
    destroyed: [missing],
  });
  const malformed: Record<string, Json>[] = [
    { ...good, accountId: randomUUID() },
    { ...good, created: {} },
    { ...good, notCreated: { a: { type: "forbidden" } } },
    { ...good, created: { a: { id: first }, b: { id: first } } },
    { ...good, updated: { [randomUUID()]: null } },
    { ...good, notDestroyed: { [missing]: { type: "notFound" } } },
    { ...good, destroyed: [missing, missing] },
    { ...good, notCreated: { other: { type: "forbidden" } } },
  ];
  for (const result of malformed)
    await assert.rejects(
      caller(result).setMailboxes(actor, session, accountId, input),
      (error) => error instanceof EngineError && error.code === "invalidResponse",
    );
  assert.equal(
    (await caller(good).setMailboxes(actor, session, accountId, input)).destroyed?.[0],
    missing,
  );
});

test("mailbox no-op preserves null outcomes and unchanged state", async () => {
  const result = outcome({ newState: "before" });
  assert.deepEqual(
    await caller(result).setMailboxes(actor, session, accountId, { ifInState: "before" }),
    result,
  );
});

test("mailbox method failures and uncertain transport are finite and never retried", async () => {
  for (const [wire, expected] of [
    ["stateMismatch", "stateMismatch"],
    ["accountNotFound", "accountNotFound"],
    ["forbidden", "forbidden"],
    ["serverFail", "unavailable"],
    ["PRIVATE", "rejected"],
  ]) {
    let attempts = 0;
    const client = createMailboxClient(async () => {
      attempts++;
      return {
        sessionState: "session",
        methodResponses: [["error", { type: wire, description: "PRIVATE DETAIL" }, "request"]],
      };
    }, failure);
    await assert.rejects(
      client.setMailboxes(actor, session, accountId, { ifInState: "before" }),
      (error) =>
        error instanceof EngineError &&
        error.code === expected &&
        !error.message.includes("PRIVATE"),
    );
    assert.equal(attempts, 1);
  }
  let attempts = 0;
  const client = createMailboxClient(async () => {
    attempts++;
    throw new EngineError("unavailable", 503);
  }, failure);
  await assert.rejects(
    client.setMailboxes(actor, session, accountId, {
      ifInState: "before",
      create: { x: { name: "Do not retry" } },
    }),
  );
  assert.equal(attempts, 1);
});

test("mailbox facade uses advertised method support without inventing a capability", () => {
  const calls: Parameters<Call>[2] = [
    ["Mailbox/set", { accountId, ifInState: "before" }, "request"],
  ];
  const standard: JmapSession = { ...session, capabilities: { [JMAP_CORE]: {}, [JMAP_MAIL]: {} } };
  assert.deepEqual(
    requestCapabilities(standard, calls, () => failure("unsupportedCapability")),
    [JMAP_CORE, JMAP_MAIL],
  );
  const preview: JmapSession = {
    ...session,
    capabilities: { [JMAP_CORE]: {}, [JMAP_PREVIEW]: { supportedMethods: ["Mailbox/set"] } },
  };
  assert.deepEqual(
    requestCapabilities(preview, calls, () => failure("unsupportedCapability")),
    [JMAP_CORE, JMAP_PREVIEW],
  );
  assert.throws(() =>
    requestCapabilities({ ...session, capabilities: { [JMAP_CORE]: {} } }, calls, () =>
      failure("unsupportedCapability"),
    ),
  );
});
