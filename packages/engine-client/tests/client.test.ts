import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { generateKeyPair, jwtVerify } from "jose";
import { createEngineClient, EngineError, JMAP_CORE, JMAP_PREVIEW } from "../src/index";

const responseId = randomUUID();
async function fixture(handler: typeof fetch) {
  const management = await generateKeyPair("EdDSA");
  const delegation = await generateKeyPair("EdDSA");
  const client = createEngineClient({
    baseUrl: "http://127.0.0.1:43870",
    allowLoopbackHttp: true,
    management: { kid: "management-dev", key: management.privateKey },
    delegation: { kid: "delegation-dev", key: delegation.privateKey },
    fetch: handler,
  });
  return { client, management, delegation };
}
const json = (value: unknown, status = 200) =>
  new Response(JSON.stringify(value), { status, headers: { "content-type": "application/json" } });

test("management and delegated requests use independent keys, audiences and current actor context", async () => {
  let keys: Awaited<ReturnType<typeof fixture>>;
  let calls = 0;
  const actor = {
    tenantId: randomUUID(),
    authIssuer: "https://auth.example.invalid/api/auth",
    authSubject: "alice",
  };
  keys = await fixture(async (input, init) => {
    calls++;
    const header = new Headers(init?.headers).get("Authorization");
    assert(header);
    const token = header.slice(7);
    const delegated = String(input).endsWith("/jmap/session");
    const verified = await jwtVerify(
      token,
      delegated ? keys.delegation.publicKey : keys.management.publicKey,
      {
        issuer: "urn:kurriermail:web",
        audience: `urn:kurriermail:engine:${delegated ? "data" : "management"}`,
        algorithms: ["EdDSA"],
      },
    );
    assert.equal(
      verified.protectedHeader.typ,
      `kurriermail-engine-${delegated ? "delegation" : "management"}+jwt`,
    );
    assert.equal(verified.payload.sub, delegated ? actor.authSubject : "kurriermail-web");
    assert.equal(typeof verified.payload.exp, "number");
    assert.equal(typeof verified.payload.iat, "number");
    assert.equal(Number(verified.payload.exp) - Number(verified.payload.iat), 60);
    assert.equal(verified.payload.purpose, delegated ? "user" : "management");
    assert(!("grants" in verified.payload));
    if (delegated) {
      assert.equal(verified.payload.actorIssuer, actor.authIssuer);
      assert.equal(verified.payload.tenantId, actor.tenantId);
      return json({
        capabilities: { [JMAP_CORE]: {}, [JMAP_PREVIEW]: { supportedMethods: ["Email/get"] } },
        accounts: {},
        primaryAccounts: {},
        username: "alice",
        apiUrl: "http://127.0.0.1:43870/jmap",
        downloadUrl: "",
        uploadUrl: "",
        eventSourceUrl: "",
        state: "0",
      });
    }
    assert(new Headers(init?.headers).get("Idempotency-Key"));
    return json({ operationId: randomUUID(), resource: { id: responseId } });
  });
  await keys.client.management.tenants.upsert(
    "acme",
    { displayName: "Acme", active: true },
    randomUUID(),
  );
  const session = await keys.client.mail.session(actor);
  await assert.rejects(
    keys.client.mail.call(actor, session, [["EmailSubmission/set", {}, "s"]]),
    (error: unknown) => error instanceof EngineError && error.code === "unsupportedCapability",
  );
  assert.equal(calls, 2);
});

test("mutations never automatically replay uncertain responses and errors omit provider/private diagnostics", async () => {
  let attempts = 0;
  const { client } = await fixture(async () => {
    attempts++;
    throw Error("PRIVATE_SYNTHETIC_PROVIDER_TOKEN");
  });
  await assert.rejects(
    client.management.tenants.upsert("acme", { displayName: "Acme", active: true }, randomUUID()),
    (error: unknown) => {
      assert(error instanceof EngineError);
      assert.equal(error.code, "unavailable");
      assert(!String(error).includes("PRIVATE_SYNTHETIC"));
      return true;
    },
  );
  assert.equal(attempts, 1);
});

test("prepared credentials are stable for an explicit retry and engine responses never include the secret", async () => {
  let previous: string | undefined;
  const { client } = await fixture(async (_input, init) => {
    const current = String(init?.body);
    if (previous) assert.equal(current, previous);
    previous = current;
    return json({ operationId: responseId, resource: { id: responseId, label: "MacBook" } });
  });
  const prepared = client.management.credentials.prepare();
  const input = {
    principalId: randomUUID(),
    label: "MacBook",
    protocols: ["imap", "smtp"] as ("imap" | "smtp")[],
    secret: prepared.secret,
  };
  const tenant = randomUUID();
  const first = await client.management.credentials.create(
    tenant,
    prepared.externalKey,
    input,
    prepared.operationId,
  );
  await client.management.credentials.create(
    tenant,
    prepared.externalKey,
    input,
    prepared.operationId,
  );
  assert(!JSON.stringify(first).includes(prepared.secret));
});

test("discovery cannot redirect signed requests to another origin", async () => {
  const { client } = await fixture(async () =>
    json({
      capabilities: { [JMAP_CORE]: {} },
      accounts: {},
      primaryAccounts: {},
      username: "alice",
      apiUrl: "https://foreign.example.invalid/jmap",
      downloadUrl: "",
      uploadUrl: "",
      eventSourceUrl: "",
      state: "0",
    }),
  );
  await assert.rejects(
    client.mail.session({
      tenantId: randomUUID(),
      authIssuer: "https://auth.example.invalid",
      authSubject: "alice",
    }),
    (error: unknown) => error instanceof EngineError && error.code === "invalidDestination",
  );
});

test("DAV edits preserve partial intent, carry exact conditional ETags and delegated credentials", async () => {
  const actor = {
    tenantId: randomUUID(),
    authIssuer: "http://auth.example.invalid",
    authSubject: "bob",
  };
  const collection = randomUUID(),
    object = randomUUID();
  let keys: Awaited<ReturnType<typeof fixture>>;
  keys = await fixture(async (input, init) => {
    assert(String(input).endsWith(`/dav/v1/collections/${collection}/objects/${object}`));
    assert.equal(init?.method, "PATCH");
    const headers = new Headers(init?.headers);
    assert.equal(headers.get("If-Match"), '"previous-etag"');
    assert.equal(headers.get("Idempotency-Key"), null);
    const bearer = headers.get("Authorization");
    assert(bearer);
    const verified = await jwtVerify(bearer.slice(7), keys.delegation.publicKey, {
      audience: "urn:kurriermail:engine:data",
      algorithms: ["EdDSA"],
    });
    assert.equal(verified.payload.sub, actor.authSubject);
    assert.deepEqual(JSON.parse(String(init?.body)), {
      contact: { note: "Synthetic updated note" },
    });
    return json({
      object: {
        id: object,
        name: `${object}.vcf`,
        uid: object,
        etag: '"new-etag"',
        kind: "addressbook",
        editable: true,
        contact: { fullName: "Synthetic contact", note: "Synthetic updated note" },
      },
    });
  });
  const result = await keys.client.dav.objects.update(
    actor,
    collection,
    object,
    '"previous-etag"',
    { contact: { note: "Synthetic updated note" } },
  );
  assert.equal(result.etag, '"new-etag"');
});
test("DAV precondition conflicts are explicit and never automatically replay writes", async () => {
  let attempts = 0;
  const { client } = await fixture(async () => {
    attempts++;
    return json(
      { error: { code: "preconditionFailed", message: "PRIVATE_SYNTHETIC_RESOURCE" } },
      412,
    );
  });
  await assert.rejects(
    client.dav.objects.remove(
      { tenantId: randomUUID(), authIssuer: "https://auth.example.invalid", authSubject: "alice" },
      randomUUID(),
      randomUUID(),
      '"stale"',
    ),
    (error: unknown) => {
      assert(error instanceof EngineError);
      assert.equal(error.status, 412);
      assert.equal(error.code, "preconditionFailed");
      assert(!String(error).includes("PRIVATE_SYNTHETIC"));
      return true;
    },
  );
  assert.equal(attempts, 1);
});

test("raw JMAP batches retain result/creation references and validate the requested creation map without replay", async () => {
  const actor = {
    tenantId: randomUUID(),
    authIssuer: "https://auth.example.invalid",
    authSubject: "alice",
  };
  const current = {
    accounts: {},
    primaryAccounts: {},
    username: "alice",
    downloadUrl: "",
    uploadUrl: "",
    eventSourceUrl: "",
    state: "session",
    apiUrl: "http://127.0.0.1:43870/jmap",
    capabilities: { [JMAP_CORE]: {}, [JMAP_PREVIEW]: { supportedMethods: ["Mailbox/set"] } },
  } as import("../src/types").JmapSession;
  const folderId = randomUUID();
  let attempts = 0;
  const { client } = await fixture(async (_input, init) => {
    attempts++;
    const sent = JSON.parse(String(init?.body));
    assert.deepEqual(sent.using, [JMAP_CORE, JMAP_PREVIEW]);
    assert.deepEqual(sent.createdIds, { previous: "existing-id" });
    assert.equal(sent.methodCalls[0][1].create.child.parentId, "#parent");
    assert.deepEqual(sent.methodCalls[1][1]["#ids"], {
      resultOf: "folders",
      name: "Mailbox/set",
      path: "/created/parent/id",
    });
    return json({
      sessionState: "session",
      methodResponses: [
        ["Mailbox/set", { created: { parent: { id: folderId } } }, "folders"],
        ["Core/echo", { ids: folderId }, "echo"],
      ],
      ...(attempts === 1 ? { createdIds: { previous: "existing-id", parent: folderId } } : {}),
    });
  });
  const calls: import("../src/types").MethodCall[] = [
    [
      "Mailbox/set",
      { create: { child: { name: "Child", parentId: "#parent" }, parent: { name: "Parent" } } },
      "folders",
    ],
    [
      "Core/echo",
      { "#ids": { resultOf: "folders", name: "Mailbox/set", path: "/created/parent/id" } },
      "echo",
    ],
  ];
  const result = await client.mail.call(actor, current, calls, {
    createdIds: { previous: "existing-id" },
  });
  assert.equal(result.createdIds?.parent, folderId);
  assert.equal(result.methodResponses.length, 2);
  await assert.rejects(
    client.mail.call(actor, current, calls, { createdIds: { previous: "existing-id" } }),
    (error) => error instanceof EngineError && error.code === "invalidResponse",
  );
  assert.equal(attempts, 2, "malformed mutation response must not trigger an automatic retry");
});
