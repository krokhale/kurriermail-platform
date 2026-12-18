import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { deliveryPending, deliveryProgressSchema, deliverySchema } from "../src/delivery";
import { EngineError } from "../src/index";
import { createSubmissionClient } from "../src/submission";
import type { JmapSession } from "../src/types";

const empty = {
  smtpAcceptedAt: null,
  bouncedAt: null,
  complainedAt: null,
  delayedAt: null,
  rejectedAt: null,
  errorCode: null,
};
const acceptedAt = "2026-12-18T21:35:00Z";
const base = {
  transport: "ses",
  status: "providerAccepted",
  errorCode: null,
  providerMessageId: "opaque-provider-id",
  providerAcceptedAt: acceptedAt,
  recipientResults: { "alice@fixture.example.invalid": empty },
};
test("provider acceptance remains pending; public progress excludes provider internals", () => {
  const delivery = deliverySchema.parse(base);
  assert.equal(delivery.status, "providerAccepted");
  const progress = deliveryProgressSchema.parse(delivery);
  assert.equal(deliveryPending(progress), true);
  assert(!("providerMessageId" in progress));
  assert(!("providerAcceptedAt" in progress));
  assert.equal(
    deliveryPending(
      deliveryProgressSchema.parse({
        ...base,
        status: "uncertain",
        errorCode: "acceptanceUncertain",
      }),
    ),
    true,
  );
});
test("partial and late negative outcomes preserve earlier acceptance while pending recipients can still reconcile", () => {
  const delivery = deliveryProgressSchema.parse({
    ...base,
    status: "deliveryIssue",
    recipientResults: {
      "alice@fixture.example.invalid": {
        ...empty,
        smtpAcceptedAt: acceptedAt,
        bouncedAt: "2026-12-18T21:36:00Z",
        errorCode: "recipientBounced",
      },
      "bob@fixture.example.invalid": empty,
    },
  });
  assert.equal(deliveryPending(delivery), true);
  assert.equal(delivery.transport, "ses");
  if (delivery.transport === "ses") {
    assert.equal(
      delivery.recipientResults["alice@fixture.example.invalid"]?.smtpAcceptedAt,
      acceptedAt,
    );
    assert(delivery.recipientResults["alice@fixture.example.invalid"]?.bouncedAt);
    delivery.recipientResults["bob@fixture.example.invalid"] = {
      ...empty,
      smtpAcceptedAt: acceptedAt,
    };
    assert.equal(deliveryPending(delivery), false);
  }
});
test("unknown provider diagnostics fail validation and internal delivery remains compatible", () => {
  assert.equal(
    deliverySchema.safeParse({ ...base, errorCode: "PRIVATE_RAW_PROVIDER_DIAGNOSTIC" }).success,
    false,
  );
  assert.equal(
    deliverySchema.safeParse({ ...base, status: "accepted-is-delivered" }).success,
    false,
  );
  const internal = deliverySchema.parse({
    transport: "internal",
    status: "delivered",
    errorCode: null,
  });
  assert.equal(deliveryPending(internal), false);
  assert.deepEqual(internal, { transport: "internal", status: "delivered", errorCode: null });
  assert.equal(deliverySchema.safeParse({ ...base, recipientResults: {} }).success, false);
});

test("SDK status reads retain provider facts and reject unknown status without replaying submission", async () => {
  let reads = 0;
  let delivery = base;
  const submissionId = randomUUID();
  const client = createSubmissionClient(
    async (_actor, _session, calls) => {
      reads += 1;
      assert.equal(calls.length, 1);
      assert.equal(calls[0]?.[0], "EmailSubmission/get");
      return {
        methodResponses: [
          [
            "EmailSubmission/get",
            {
              list: [
                {
                  id: submissionId,
                  emailId: randomUUID(),
                  identityId: randomUUID(),
                  undoStatus: "final",
                  kurrierDelivery: delivery,
                },
              ],
            },
            "request",
          ],
        ],
        sessionState: "state",
      };
    },
    (code, status) => new EngineError(code, status),
  );
  const read = () =>
    client.submission(
      {
        tenantId: randomUUID(),
        authIssuer: "https://auth.example.invalid",
        authSubject: "fixture",
      },
      {} as JmapSession,
      randomUUID(),
      submissionId,
    );
  assert.deepEqual((await read()).kurrierDelivery, base);
  delivery = { ...base, status: "unknown-provider-status" };
  await assert.rejects(
    read(),
    (error) => error instanceof EngineError && error.code === "invalidResponse",
  );
  assert.equal(reads, 2);
});
