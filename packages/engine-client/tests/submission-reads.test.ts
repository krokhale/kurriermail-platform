import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError } from "../src/index";
import type { Call } from "../src/method";
import { createSubmissionClient } from "../src/submission";
import type { JmapSession, Json } from "../src/types";

const actor = {
  tenantId: randomUUID(),
  authIssuer: "https://auth.example.invalid",
  authSubject: "alice",
};
const session = {} as JmapSession;
const accountId = randomUUID(),
  identityId = randomUUID(),
  submissionId = randomUUID(),
  missing = randomUUID();
const failure = (code: string, status?: number) => new EngineError(code, status);
const identity = {
  id: identityId,
  name: "Shared",
  email: "shared@example.invalid",
  replyTo: [],
  bcc: [],
  textSignature: "",
  htmlSignature: "",
  mayDelete: false,
};
const submission = {
  id: submissionId,
  emailId: randomUUID(),
  identityId,
  undoStatus: "final",
  kurrierDelivery: { transport: "internal", status: "delivered", errorCode: null },
};
function fixture(
  name: "Identity/get" | "EmailSubmission/get",
  value: Record<string, Json>,
  observe: (calls: Parameters<Call>[2]) => void = () => {},
) {
  return createSubmissionClient(async (_actor, _session, calls) => {
    observe(calls);
    return { sessionState: "session", methodResponses: [[name, value, "request"]] };
  }, failure);
}
const envelope = (list: Json[], notFound: string[] = []) => ({
  accountId,
  state: "read-state",
  list,
  notFound,
});

test("identity reads retain complete fields, state and missing IDs with bounded first-order deduplication", async () => {
  let attempts = 0;
  const result = await fixture("Identity/get", envelope([identity], [missing]), (calls) => {
    attempts++;
    assert.equal(calls[0]?.[0], "Identity/get");
    assert.deepEqual(calls[0]?.[1].ids, [identityId, missing]);
    assert.deepEqual(new Set(calls[0]?.[1].properties as string[]), new Set(Object.keys(identity)));
  }).getIdentities(actor, session, accountId, [identityId, missing, identityId, missing]);
  assert.deepEqual(result, envelope([identity], [missing]));
  assert.equal(attempts, 1);
});

test("submission batches keep status projections, missing IDs and state without requesting unrelated fields", async () => {
  const result = await fixture(
    "EmailSubmission/get",
    envelope([submission], [missing]),
    (calls) => {
      assert.deepEqual(calls[0]?.[1], {
        accountId,
        ids: [submissionId, missing],
        properties: Object.keys(submission),
      });
    },
  ).getSubmissions(actor, session, accountId, [submissionId, missing]);
  assert.deepEqual(result, envelope([submission], [missing]));
});

test("both get envelopes reject cross-account, omitted, foreign, overlapping or duplicate outcomes", async () => {
  for (const kind of ["identity", "submission"] as const) {
    const object = kind === "identity" ? identity : submission;
    const name = kind === "identity" ? "Identity/get" : "EmailSubmission/get";
    const good = envelope([object], [missing]);
    for (const value of [
      { ...good, accountId: randomUUID() },
      { ...good, state: "" },
      { ...good, list: [] },
      { ...good, notFound: [] },
      { ...good, list: [object, object] },
      { ...good, notFound: [missing, missing] },
      { ...good, notFound: [object.id] },
      { ...good, list: [{ ...object, id: randomUUID() }] },
      { ...good, list: [object], notFound: [randomUUID()] },
    ]) {
      const client = fixture(name, value);
      await assert.rejects(
        kind === "identity"
          ? client.getIdentities(actor, session, accountId, [object.id, missing])
          : client.getSubmissions(actor, session, accountId, [object.id, missing]),
        (error) => error instanceof EngineError && error.code === "invalidResponse",
      );
    }
  }
});

test("null/all and empty-ID reads retain empty state envelopes but never accept stray notFound or object IDs", async () => {
  for (const ids of [null, []]) {
    assert.deepEqual(
      await fixture("Identity/get", envelope([])).getIdentities(actor, session, accountId, ids),
      envelope([]),
    );
    assert.deepEqual(
      await fixture("EmailSubmission/get", envelope([])).getSubmissions(
        actor,
        session,
        accountId,
        ids,
      ),
      envelope([]),
    );
  }
  await assert.rejects(
    fixture("Identity/get", envelope([identity], [missing])).getIdentities(
      actor,
      session,
      accountId,
    ),
  );
  await assert.rejects(
    fixture("EmailSubmission/get", envelope([submission])).getSubmissions(
      actor,
      session,
      accountId,
      [],
    ),
  );
});

test("existing helpers retain minimal identity and single-status behavior with exact binding and notFound", async () => {
  const identities = await fixture("Identity/get", envelope([identity])).identities(
    actor,
    session,
    accountId,
  );
  assert.deepEqual(identities, [{ id: identityId, name: identity.name, email: identity.email }]);
  assert.deepEqual(
    await fixture("EmailSubmission/get", envelope([submission])).submission(
      actor,
      session,
      accountId,
      submissionId,
    ),
    submission,
  );
  await assert.rejects(
    fixture("EmailSubmission/get", envelope([submission])).submission(
      actor,
      session,
      accountId,
      missing,
    ),
    (error) => error instanceof EngineError && error.code === "invalidResponse",
  );
  await assert.rejects(
    fixture("EmailSubmission/get", envelope([], [missing])).submission(
      actor,
      session,
      accountId,
      missing,
    ),
    (error) => error instanceof EngineError && error.code === "notFound" && error.status === 404,
  );
});

test("read limits and canonical UUID inputs reject before transport, including repeated IDs above the input cap", async () => {
  let attempts = 0;
  const client = createSubmissionClient(async () => {
    attempts++;
    throw Error("Unexpected call");
  }, failure);
  for (const ids of [
    ["bad"],
    ["AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA"],
    Array.from({ length: 101 }, () => identityId),
  ]) {
    await assert.rejects(client.getIdentities(actor, session, accountId, ids));
    await assert.rejects(client.getSubmissions(actor, session, accountId, ids));
  }
  await assert.rejects(client.getIdentities(actor, session, "bad"));
  assert.equal(attempts, 0);
});

test("get failures preserve finite capacity and permission errors without private descriptions or retries", async () => {
  for (const [wire, expected] of [
    ["tooManyObjects", "tooManyObjects"],
    ["tooManyIdentities", "tooManyIdentities"],
    ["forbidden", "forbidden"],
    ["serverFail", "unavailable"],
    ["PRIVATE", "rejected"],
  ]) {
    let attempts = 0;
    const client = createSubmissionClient(async () => {
      attempts++;
      return {
        sessionState: "state",
        methodResponses: [["error", { type: wire, description: "PRIVATE" }, "request"]],
      };
    }, failure);
    await assert.rejects(
      client.getSubmissions(actor, session, accountId, [submissionId]),
      (error) =>
        error instanceof EngineError &&
        error.code === expected &&
        !error.message.includes("PRIVATE"),
    );
    assert.equal(attempts, 1);
  }
});
