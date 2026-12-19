import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { z } from "zod";
import { createHeaderClient, type HeaderForm, type HeaderSelector } from "../src/headers";
import { EngineError } from "../src/index";
import type { Call } from "../src/method";
import { JMAP_MAIL, JMAP_PREVIEW, type JmapSession, type Json } from "../src/types";

const accountId = randomUUID(),
  emailId = randomUUID(),
  missing = randomUUID();
const blobId = `u_${randomUUID()}`,
  broken = `u_${randomUUID()}`;
const actor = {
  tenantId: randomUUID(),
  authIssuer: "https://auth.example.invalid",
  authSubject: "alice",
};
const session = {
  capabilities: { [JMAP_PREVIEW]: { features: { headerProjections: true } } },
} as unknown as JmapSession;
const failure = (code: string, status?: number) => new EngineError(code, status);
const invalidResponse = (error: unknown) =>
  error instanceof EngineError && error.code === "invalidResponse";
function result(method: string, body: unknown, callId = "headers") {
  return {
    sessionState: "session",
    methodResponses: [
      [method, body as Record<string, Json>, callId] as [string, Record<string, Json>, string],
    ],
  };
}
const response = (fields: Record<string, unknown> = {}) => ({
  accountId,
  state: "state",
  list: [{ id: emailId, ...fields }],
  notFound: [] as string[],
});
const parsed = (fields: Record<string, unknown> = {}) => ({
  accountId,
  parsed: { [blobId]: { blobId, ...fields } },
  notParsable: null as string[] | null,
  notFound: null as string[] | null,
});

test("header reads request only explicit root fields and retain exact selector spelling/order", async () => {
  const selectors: HeaderSelector[] = [
    { name: "X-Test" },
    { name: "X-Test" },
    { name: "x-test", form: "Text", all: true },
    { name: "X-Missing", form: "Raw" },
  ];
  const headers = [
    { name: "X-Test", value: " first\r\n\tcontinued" },
    { name: "X-Test", value: " second" },
  ];
  const before = JSON.stringify(selectors);
  const api = createHeaderClient(async (who, current, calls) => {
    assert.equal(who, actor);
    assert.equal(current, session);
    assert.deepEqual(calls, [
      [
        "Email/get",
        {
          accountId,
          ids: [emailId, missing, emailId],
          properties: [
            "id",
            "headers",
            "header:X-Test:asRaw",
            "header:X-Test:asRaw",
            "header:x-test:asText:all",
            "header:X-Missing:asRaw",
          ],
        },
        "headers",
      ],
    ]);
    return result("Email/get", {
      ...response({
        headers,
        "header:X-Test:asRaw": " second",
        "header:x-test:asText:all": ["first\tcontinued", "second"],
        "header:X-Missing:asRaw": null,
        subject: "UNREQUESTED",
      }),
      notFound: [missing],
    });
  }, failure);
  const value = await api.getMessageHeaders(
    actor,
    session,
    accountId,
    [emailId, missing, emailId],
    selectors,
    { includeRaw: true },
  );
  assert.equal(JSON.stringify(selectors), before);
  assert.deepEqual(value.list[0], {
    id: emailId,
    headers,
    fields: [
      {
        property: "header:X-Test:asRaw",
        name: "X-Test",
        form: "Raw",
        all: false,
        value: " second",
      },
      {
        property: "header:x-test:asText:all",
        name: "x-test",
        form: "Text",
        all: true,
        value: ["first\tcontinued", "second"],
      },
      {
        property: "header:X-Missing:asRaw",
        name: "X-Missing",
        form: "Raw",
        all: false,
        value: null,
      },
    ],
  });
  assert.deepEqual(value.notFound, [missing]);
  assert(!JSON.stringify(value).includes("UNREQUESTED"));
  assert(!Object.hasOwn(value.list[0] ?? {}, "bodyValues"));
});

test("all seven forms preserve nested occurrence shapes, null failures and large address lists", async () => {
  const many = Array.from({ length: 600 }, (_, i) => ({
    name: null,
    email: `user${i}@example.invalid`,
  }));
  const cases: [HeaderForm, unknown][] = [
    ["Raw", " raw\r\n\tfold"],
    ["Text", "Café"],
    ["Addresses", many],
    [
      "GroupedAddresses",
      [
        { name: "Team", addresses: many },
        { name: null, addresses: [] },
      ],
    ],
    ["MessageIds", Array.from({ length: 600 }, (_, i) => `id${i}@example.invalid`)],
    ["Date", "2026-12-19T13:00:00+05:30"],
    ["URLs", ["https://example.invalid/unsubscribe"]],
  ];
  for (const [form, value] of cases) {
    const property = `header:X-Custom:as${form}`;
    const nullable = ["MessageIds", "Date", "URLs"].includes(form);
    const occurrences = nullable ? [value, null, value] : [value, value];
    const api = createHeaderClient(
      async () =>
        result(
          "Email/get",
          response({
            [property]: value,
            [`${property}:all`]: occurrences,
            [`header:X-Absent:as${form}`]: null,
            [`header:X-Absent:as${form}:all`]: [],
          }),
        ),
      failure,
    );
    const read = await api.getMessageHeaders(
      actor,
      session,
      accountId,
      [emailId],
      [
        { name: "X-Custom", form },
        { name: "X-Custom", form, all: true },
        { name: "X-Absent", form },
        { name: "X-Absent", form, all: true },
      ],
    );
    assert.deepEqual(
      read.list[0]?.fields.map((field) => field.value),
      [value, occurrences, null, []],
    );
  }
});

test("header parse retains the complete ordered outcome partition and source binding", async () => {
  const absent = `u_${randomUUID()}`;
  const api = createHeaderClient(async (_who, _current, calls) => {
    assert.deepEqual(calls[0]?.[1], {
      accountId,
      blobIds: [absent, blobId, broken, blobId],
      properties: ["blobId", "header:Subject:asText"],
    });
    return result("Email/parse", {
      ...parsed({
        "header:Subject:asText": "Café",
        headers: [{ name: "Private", value: "HIDDEN" }],
      }),
      notParsable: [broken],
      notFound: [absent],
    });
  }, failure);
  const value = await api.parseMessageHeaders(
    actor,
    session,
    accountId,
    [absent, blobId, broken, blobId],
    [{ name: "Subject", form: "Text" }],
  );
  assert.equal(value.parsed?.[blobId]?.blobId, blobId);
  assert.equal(value.parsed?.[blobId]?.fields[0]?.value, "Café");
  assert.deepEqual(value.notParsable, [broken]);
  assert.deepEqual(value.notFound, [absent]);
  assert(!JSON.stringify(value).includes("HIDDEN"));
  for (const body of [
    { ...parsed(), accountId: randomUUID() },
    { ...parsed(), parsed: { [blobId]: { blobId: broken } } },
    { ...parsed(), notFound: [blobId] },
    { ...parsed(), parsed: null },
    { ...parsed(), parsed: {} },
    { ...parsed(), notFound: [] },
    { ...parsed(), parsed: null, notFound: [broken, blobId] },
  ]) {
    const invalid = createHeaderClient(async () => result("Email/parse", body), failure);
    await assert.rejects(
      invalid.parseMessageHeaders(
        actor,
        session,
        accountId,
        body.notFound?.length === 2 ? [blobId, broken] : [blobId],
        [],
      ),
      invalidResponse,
    );
  }
  const empty = createHeaderClient(
    async () =>
      result("Email/parse", { accountId, parsed: null, notParsable: null, notFound: null }),
    failure,
  );
  assert.equal((await empty.parseMessageHeaders(actor, session, accountId, [], [])).parsed, null);
});

test("header Date preserves leap-second strings in scalar and all-occurrence Get/Parse projections", async () => {
  const selectors: HeaderSelector[] = [
    { name: "Date", form: "Date" },
    { name: "Date", form: "Date", all: true },
  ];
  for (const date of [
    "2016-12-31T23:59:60Z",
    "2016-12-31T15:59:60-08:00",
    "2017-01-01T05:29:60.5+05:30",
  ]) {
    const fields = { "header:Date:asDate": date, "header:Date:asDate:all": [date, null] };
    const api = createHeaderClient(
      async (_who, _session, calls) =>
        calls[0]?.[0] === "Email/get"
          ? result("Email/get", response(fields))
          : result("Email/parse", parsed(fields)),
      failure,
    );
    const get = await api.getMessageHeaders(actor, session, accountId, [emailId], selectors);
    const parse = await api.parseMessageHeaders(actor, session, accountId, [blobId], selectors);
    for (const projection of [get.list[0], parse.parsed?.[blobId]])
      assert.deepEqual(
        projection?.fields.map((field) => field.value),
        [date, [date, null]],
      );
  }
  for (const date of [
    "2016-12-31T23:59:61Z",
    "2016-13-31T23:59:60Z",
    "2016-12-32T23:59:60Z",
    "2016-12-31T24:59:60Z",
    "2016-12-31T23:59:60+24:00",
  ]) {
    const api = createHeaderClient(
      async () =>
        result(
          "Email/get",
          response({ "header:Date:asDate": date, "header:Date:asDate:all": [date] }),
        ),
      failure,
    );
    await assert.rejects(
      api.getMessageHeaders(actor, session, accountId, [emailId], selectors),
      invalidResponse,
    );
  }
});

test("header schemas reject inconsistent values and response identity without repairing content", async () => {
  const selectors: HeaderSelector[] = [{ name: "References", form: "MessageIds", all: true }];
  const property = "header:References:asMessageIds:all";
  for (const body of [
    response(),
    response({ [property]: ["flattened@example.invalid"] }),
    response({ [property]: [["valid@example.invalid"], 7] }),
    response({ [property]: [[null]] }),
    { ...response({ [property]: [] }), accountId: randomUUID() },
    { ...response({ [property]: [] }), notFound: [emailId] },
    { ...response({ [property]: [] }), list: [{ id: missing, [property]: [] }] },
  ]) {
    const api = createHeaderClient(async () => result("Email/get", body), failure);
    await assert.rejects(
      api.getMessageHeaders(actor, session, accountId, [emailId], selectors),
      invalidResponse,
    );
  }
  const invalid = createHeaderClient(
    async () => result("Email/get", response({ "header:Date:asDate": "not-a-date" })),
    failure,
  );
  await assert.rejects(
    invalid.getMessageHeaders(
      actor,
      session,
      accountId,
      [emailId],
      [{ name: "Date", form: "Date" }],
    ),
    invalidResponse,
  );
  const raw = createHeaderClient(async () => result("Email/get", response()), failure);
  await assert.rejects(
    raw.getMessageHeaders(actor, session, accountId, [emailId], [], { includeRaw: true }),
    invalidResponse,
  );
});

test("header input limits count duplicate wire fields and fail before transport", async () => {
  let attempts = 0;
  const api = createHeaderClient(async (_who, _current, calls) => {
    attempts++;
    const properties = calls[0]?.[1].properties as string[];
    assert.equal(properties.length, 100);
    return result("Email/get", response({ "header:X-Test:asRaw": null, headers: [] }));
  }, failure);
  for (const [selectors, options] of [
    [Array.from({ length: 100 }, () => ({ name: "X-Test" })), {}],
    [Array.from({ length: 99 }, () => ({ name: "X-Test" })), { includeRaw: true }],
    [[{ name: "Bad:Name" }], {}],
    [[{ name: "Bad\rName" }], {}],
    [[{ name: "" }], {}],
    [[{ name: "é" }], {}],
    [[{ name: "a".repeat(256) }], {}],
    [[{ name: "X-Test", form: "Unknown" }], {}],
    [[{ name: "X-Test", all: null }], {}],
    [[], { includeRaw: null }],
  ]) {
    await assert.rejects(
      api.getMessageHeaders(
        actor,
        session,
        accountId,
        [emailId],
        selectors as HeaderSelector[],
        options as { includeRaw?: boolean },
      ),
      z.ZodError,
    );
  }
  await assert.rejects(
    api.getMessageHeaders(actor, session, accountId, Array(101).fill(emailId), []),
    z.ZodError,
  );
  await assert.rejects(
    api.parseMessageHeaders(actor, session, accountId, Array(101).fill(blobId), []),
    z.ZodError,
  );
  assert.equal(attempts, 0);
  const first = await api.getMessageHeaders(
    actor,
    session,
    accountId,
    [emailId],
    Array.from({ length: 99 }, () => ({ name: "X-Test" })),
  );
  assert.equal(first.list[0]?.fields.length, 1);
  await api.getMessageHeaders(
    actor,
    session,
    accountId,
    [emailId],
    Array.from({ length: 98 }, () => ({ name: "X-Test" })),
    { includeRaw: true },
  );
  assert.equal(attempts, 2);
});

test("header discovery, finite method failures and unexpected tuples never cause retries", async () => {
  let attempts = 0;
  const call: Call = async () => {
    attempts++;
    return result("error", { type: "invalidArguments", description: "PRIVATE CONTENT" });
  };
  const api = createHeaderClient(call, failure);
  await assert.rejects(
    api.getMessageHeaders(actor, { capabilities: {} } as JmapSession, accountId, [emailId], []),
    (error: unknown) => error instanceof EngineError && error.code === "unsupportedCapability",
  );
  assert.equal(attempts, 0);
  for (const capability of [
    session,
    { capabilities: { [JMAP_MAIL]: {} } } as unknown as JmapSession,
  ]) {
    await assert.rejects(
      api.getMessageHeaders(
        actor,
        capability,
        accountId,
        [emailId],
        [{ name: "From", form: "Date" }],
      ),
      (error: unknown) =>
        error instanceof EngineError &&
        error.code === "invalidArguments" &&
        !error.message.includes("PRIVATE"),
    );
  }
  assert.equal(attempts, 2);
  for (const [type, code] of [
    ["serverFail", "unavailable"],
    ["tooLarge", "tooLarge"],
    ["unknownSecret", "rejected"],
  ]) {
    const rejected = createHeaderClient(
      async () => result("error", { type, description: "PRIVATE" }),
      failure,
    );
    await assert.rejects(
      rejected.parseMessageHeaders(actor, session, accountId, [blobId], []),
      (error: unknown) =>
        error instanceof EngineError && error.code === code && !error.message.includes("PRIVATE"),
    );
  }
  for (const value of [
    result("Email/get", response(), "wrong"),
    result("Email/parse", parsed()),
    {
      sessionState: "s",
      methodResponses: [
        ...result("Email/get", response()).methodResponses,
        ...result("Email/get", response()).methodResponses,
      ],
    },
  ]) {
    const wrong = createHeaderClient(async () => value, failure);
    await assert.rejects(
      wrong.getMessageHeaders(actor, session, accountId, [emailId], []),
      invalidResponse,
    );
  }
});
