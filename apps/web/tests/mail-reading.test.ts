import assert from "node:assert/strict";
import test from "node:test";
import { type EngineClient, EngineError, type JmapSession } from "@kurrier/engine";
import { readSelectedEmail } from "../lib/helpers/mail/data";

const actor = {
  tenantId: "tenant",
  authIssuer: "https://auth.example.invalid",
  authSubject: "alice",
};
const summary = { id: "email", subject: "Authorized metadata" };
function client(code: string, summaryFailure?: Error) {
  let summaries = 0;
  const engine = {
    mail: {
      getMessages: async () => {
        throw new EngineError(code);
      },
      getMessageSummaries: async () => {
        summaries++;
        if (summaryFailure) throw summaryFailure;
        return { list: [summary] };
      },
    },
  } as unknown as EngineClient;
  return { engine, summaries: () => summaries };
}

test("a malformed or oversized body preserves a newly authorized summary without inventing content", async () => {
  for (const code of ["invalidData", "tooLarge"]) {
    const fixture = client(code);
    const result = await readSelectedEmail(
      fixture.engine,
      actor,
      {} as JmapSession,
      "account",
      "email",
    );
    assert.equal(result.selected, summary);
    assert.equal(result.content, null);
    assert.equal(result.bodyUnavailable, true);
    assert.equal(fixture.summaries(), 1);
  }
});

test("authorization and storage failures never fall back to a stale summary", async () => {
  for (const code of ["forbidden", "notFound", "unavailable"]) {
    const fixture = client(code);
    await assert.rejects(
      readSelectedEmail(fixture.engine, actor, {} as JmapSession, "account", "email"),
      (e) => e instanceof EngineError && e.code === code,
    );
    assert.equal(fixture.summaries(), 0);
  }
  const denied = new EngineError("forbidden", 403),
    fixture = client("invalidData", denied);
  await assert.rejects(
    readSelectedEmail(fixture.engine, actor, {} as JmapSession, "account", "email"),
    (e) => e === denied,
  );
  assert.equal(fixture.summaries(), 1);
});
