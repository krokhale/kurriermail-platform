import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import test from "node:test";
import {
  EngineError,
  JMAP_PREVIEW,
  type Json,
  type MessageFilter,
  type MessageQuery,
} from "@kurrier/engine";
import { z } from "zod";
import { engineClient } from "../lib/helpers/engine/client";

const nativeQuery = z.object({
  accountId: z.uuid(),
  queryState: z.string(),
  canCalculateChanges: z.boolean(),
  position: z.number(),
  ids: z.array(z.uuid()),
  total: z.number().optional(),
  limit: z.number().optional(),
});
const selectedGet = z.object({
  accountId: z.uuid(),
  state: z.string(),
  list: z.array(z.object({ id: z.uuid(), threadId: z.uuid() })),
  notFound: z.array(z.uuid()),
});
const digest = (bytes: Buffer) => createHash("sha256").update(bytes).digest("hex");
const errorCode = (code: string) => (error: unknown) =>
  error instanceof EngineError && error.code === code;
type Kind = "a" | "b" | "c";
type Row = {
  id: string;
  threadId: string;
  kind: Kind;
  receivedAt: string;
  size: number;
  seen: boolean;
  flagged: boolean;
};
const lexical = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

// Run only after exact-source peer acceptance and preserving21995 handoff.
// All setup/mutations belong to this new tenant; no submission or maintenance.
test("actual SDK email queries preserve native semantics, bounded pages and current read access", async () => {
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname,
    "/kurriermail_product_test",
  );
  assert.equal(process.env.KURRIER_ENGINE_URL, "http://127.0.0.1:21995");
  const issuer = process.env.KURRIER_AUTH_ISSUER;
  assert(issuer);
  const engine = await engineClient(),
    key = randomUUID();
  const tenant = (
    await engine.management.tenants.upsert(
      key,
      { active: true, displayName: "Synthetic query boundary" },
      randomUUID(),
    )
  ).resource.id;
  try {
    const people: {
      principal: string;
      actor: { tenantId: string; authIssuer: string; authSubject: string };
    }[] = [];
    for (const name of ["owner", "reader"]) {
      const authSubject = `${name}-${key}`;
      const principal = (
        await engine.management.principals.upsert(
          authSubject,
          { active: true, authIssuer: issuer, authSubject },
          randomUUID(),
        )
      ).resource.id;
      await engine.management.members.set(tenant, principal, true, randomUUID());
      people.push({ principal, actor: { tenantId: tenant, authIssuer: issuer, authSubject } });
    }
    const owner = people[0],
      reader = people[1];
    assert(owner && reader);
    const source = (
      await engine.management.accounts.upsert(
        tenant,
        "query-source",
        { active: true, displayName: "Queries" },
        randomUUID(),
      )
    ).resource.id;
    const other = (
      await engine.management.accounts.upsert(
        tenant,
        "query-other",
        { active: true, displayName: "Other" },
        randomUUID(),
      )
    ).resource.id;
    for (const account of [source, other])
      await engine.management.access.replace(
        tenant,
        account,
        owner.principal,
        { read: true, modify: true, sendAsAddressIds: [] },
        randomUUID(),
      );
    await engine.management.access.replace(
      tenant,
      source,
      reader.principal,
      { read: true, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const session = await engine.mail.session(owner.actor);
    // Discovery is checked before any folder creation, upload or mail write.
    z.object({
      features: z.object({
        advancedQuery: z.literal(true),
        resultReferences: z.literal(true),
        threadGrouping: z.literal(true),
      }),
      maxEmailQueryCandidates: z.literal(10000),
      maxEmailQueryLimit: z.literal(1000),
    }).parse(session.capabilities[JMAP_PREVIEW]);
    const boxes = await engine.mail.getMailboxes(owner.actor, session, source);
    const inbox = boxes.list.find((box) => box.role === "inbox");
    assert(inbox);
    const made = await engine.mail.setMailboxes(owner.actor, session, source, {
      ifInState: boxes.state,
      create: { extra: { name: "Query secondary" } },
    });
    const secondary = made.created?.extra?.id;
    assert(secondary);
    const foreignInbox = (await engine.mail.getMailboxes(owner.actor, session, other)).list.find(
      (box) => box.role === "inbox",
    );
    assert(foreignInbox);
    const dates = {
      a: "Mon, 01 Jan 2024 00:00:00 +0000",
      b: "Wed, 01 Jan 2025 00:00:00 +0000",
      c: "Sun, 01 Jan 2023 00:00:00 +0000",
    };
    const subjects = { a: "Alpha query", b: "Beta query", c: "Gamma query" };
    const raws = {} as Record<Kind, Buffer>;
    const blobs = {} as Record<Kind, string>;
    for (const kind of ["a", "b", "c"] as const) {
      const head = [
        `From: Sender <sender-${kind}@example.invalid>`,
        `To: reader-${kind}@example.invalid`,
        `Cc: copy-${kind}@example.invalid`,
        `Bcc: hidden-${kind}@example.invalid`,
        `Subject: ${subjects[kind]}`,
        `Message-ID: <${kind}-${key}@query.example.invalid>`,
        `Date: ${dates[kind]}`,
      ];
      const body =
        kind === "c"
          ? [
              'Content-Type: multipart/mixed; boundary="query"',
              "",
              "--query",
              "Content-Type: text/plain",
              "",
              "Gamma body.",
              "--query",
              "Content-Type: application/octet-stream",
              'Content-Disposition: attachment; filename="query.bin"',
              "Content-Transfer-Encoding: base64",
              "",
              "AAEC/w==",
              "--query--",
              "",
            ]
          : ["Content-Type: text/plain; charset=utf-8", "", `Group ${kind} body.`, ""];
      raws[kind] = Buffer.from([...head, ...body].join("\r\n"));
      blobs[kind] = (await engine.mail.upload(owner.actor, session, source, raws[kind])).blobId;
    }
    const prepared: Record<
      string,
      {
        blobId: string;
        mailboxIds: Record<string, true>;
        keywords: Record<string, true>;
        receivedAt: string;
      }
    > = {};
    const seeds: {
      key: string;
      kind: Kind;
      receivedAt: string;
      seen: boolean;
      flagged: boolean;
    }[] = [];
    for (const [kind, count] of [
      ["a", 55],
      ["b", 4],
      ["c", 2],
    ] as const)
      for (let index = 0; index < count; index++) {
        const seedKey = `${kind}-${index}`;
        const receivedAt =
          kind === "a"
            ? `2026-01-01T00:00:${String(index).padStart(2, "0")}Z`
            : kind === "b"
              ? "2026-01-02T00:00:00Z"
              : `2026-01-03T00:00:0${index}Z`;
        const seen = kind === "b" || (kind === "a" && index !== 0),
          flagged = kind === "a" && index === 0;
        const keywords: Record<string, true> = {};
        if (seen) keywords.$seen = true;
        if (flagged) keywords.$flagged = true;
        const mailboxIds: Record<string, true> =
          kind === "a"
            ? { [inbox.id]: true }
            : kind === "b"
              ? { [inbox.id]: true, [secondary]: true }
              : { [secondary]: true };
        prepared[seedKey] = { blobId: blobs[kind], mailboxIds, keywords, receivedAt };
        seeds.push({ key: seedKey, kind, receivedAt, seen, flagged });
      }
    const imported = await engine.mail.importMessages(owner.actor, session, source, prepared);
    assert.equal(imported.notCreated, null);
    assert(imported.created);
    assert.equal(Object.keys(imported.created).length, 61);
    const rows: Row[] = seeds.map((seed) => {
      const value = imported.created?.[seed.key];
      assert(value);
      assert.equal(value.size, raws[seed.kind].length);
      return { ...seed, id: value.id, threadId: value.threadId, size: raws[seed.kind].length };
    });
    assert.equal(new Set(rows.map((row) => row.threadId)).size, 3);
    const allIds = rows.map((row) => row.id);
    const ordered = (values = rows, ascending = false) =>
      [...values]
        .sort(
          (a, b) =>
            (a.receivedAt === b.receivedAt
              ? 0
              : (a.receivedAt < b.receivedAt ? -1 : 1) * (ascending ? 1 : -1)) ||
            lexical(a.id, b.id),
        )
        .map((row) => row.id);
    const snapshots = () =>
      Promise.all([
        engine.mail.getMessageSummaries(owner.actor, session, source, allIds),
        engine.mail.getMailboxes(owner.actor, session, source),
        engine.mail.getThreads(owner.actor, session, source, [
          ...new Set(rows.map((row) => row.threadId)),
        ]),
        engine.mail.getMessageSummaries(owner.actor, session, other, []),
      ]);
    const baseline = await snapshots();
    const check = async (filter: MessageFilter, predicate: (row: Row) => boolean) => {
      const result = await engine.mail.queryMessages(owner.actor, session, source, {
        filter,
        calculateTotal: true,
        limit: null,
      });
      const expected = ordered(rows.filter(predicate));
      assert.deepEqual(result.ids, expected);
      assert.equal(result.total, expected.length);
      assert.equal(result.limit, 1000);
      return result;
    };
    await check({ inMailbox: inbox.id }, (row) => row.kind !== "c");
    await check({ inMailboxOtherThan: [inbox.id] }, (row) => row.kind !== "a");
    await check({ inMailboxOtherThan: [inbox.id, secondary] }, () => false);
    await check({ inMailbox: foreignInbox.id }, () => false);
    await check({ inMailboxOtherThan: [foreignInbox.id] }, () => true);
    await check({ before: "2026-01-02T00:00:00Z" }, (row) => row.kind === "a");
    await check({ after: "2026-01-02T00:00:00Z" }, (row) => row.kind !== "a");
    await check({ minSize: raws.a.length }, (row) => row.size >= raws.a.length);
    await check({ maxSize: raws.c.length }, (row) => row.size < raws.c.length);
    await check({ hasAttachment: true }, (row) => row.kind === "c");
    await check({ hasKeyword: "$flagged" }, (row) => row.flagged);
    await check({ notKeyword: "$seen" }, (row) => !row.seen);
    await check({ allInThreadHaveKeyword: "$seen" }, (row) => row.kind === "b");
    await check({ someInThreadHaveKeyword: "$flagged" }, (row) => row.kind === "a");
    await check({ noneInThreadHaveKeyword: "$flagged" }, (row) => row.kind !== "a");
    await check({ subject: "ALPHA" }, (row) => row.kind === "a");
    await check({ from: "sender-a@" }, (row) => row.kind === "a");
    await check({ to: "reader-b@" }, (row) => row.kind === "b");
    await check({ cc: "copy-c@" }, (row) => row.kind === "c");
    await check({ bcc: "hidden-a@" }, (row) => row.kind === "a");
    await check({ operator: "AND", conditions: [] }, () => true);
    await check({ operator: "OR", conditions: [] }, () => false);
    await check({ operator: "NOT", conditions: [] }, () => true);
    await check(
      {
        operator: "AND",
        conditions: [
          { inMailbox: inbox.id },
          { operator: "NOT", conditions: [{ allInThreadHaveKeyword: "$seen" }] },
        ],
      },
      (row) => row.kind === "a",
    );
    await check(
      { operator: "OR", conditions: [{ subject: "Beta" }, { hasAttachment: true }] },
      (row) => row.kind !== "a",
    );
    const all = await engine.mail.queryMessages(owner.actor, session, source, {
      calculateTotal: true,
      limit: null,
    });
    assert.deepEqual(all.ids, ordered());
    assert.equal(all.total, 61);
    assert.equal(all.canCalculateChanges, false);
    const implicit = await engine.mail.queryMessages(owner.actor, session, source);
    assert.deepEqual(implicit.ids, ordered().slice(0, 50));
    assert.equal(implicit.limit, 50);
    assert.equal(implicit.total, undefined);
    const explicitUndefined = await engine.mail.queryMessages(owner.actor, session, source, {
      limit: undefined,
    });
    assert.deepEqual(explicitUndefined, implicit);
    const rawCall = async (name: string, args: Record<string, Json>) => {
      const result = await engine.mail.call(owner.actor, session, [[name, args, "native"]]);
      assert.equal(result.methodResponses.length, 1);
      const tuple = result.methodResponses[0];
      assert(tuple);
      return tuple;
    };
    const rawLimits: Record<string, Json>[] = [{}, { limit: null }, { limit: 1001 }];
    for (const args of rawLimits) {
      const tuple = await rawCall("Email/query", {
        accountId: source,
        calculateTotal: true,
        ...args,
      });
      assert.equal(tuple[0], "Email/query");
      const result = nativeQuery.parse(tuple[1]);
      assert.deepEqual(result.ids, ordered());
      assert.equal(result.limit, 1000);
      assert.equal(result.total, 61);
    }
    const zero = await engine.mail.queryMessages(owner.actor, session, source, {
      limit: 0,
      calculateTotal: true,
    });
    assert.deepEqual(zero.ids, []);
    assert.equal(zero.total, 61);
    const windowAnchor = all.ids[7];
    assert(windowAnchor);
    const windows: [MessageQuery, number, string[]][] = [
      [{ position: 10, limit: 5 }, 10, ordered().slice(10, 15)],
      [{ position: -2, limit: 2, calculateTotal: true }, 59, ordered().slice(-2)],
      [{ position: -1000, limit: 1 }, 0, ordered().slice(0, 1)],
      [{ position: 1000 }, 1000, []],
      [
        { anchor: windowAnchor, anchorOffset: -2, position: 999, limit: 3 },
        5,
        ordered().slice(5, 8),
      ],
      [{ anchorOffset: 20, position: 2, limit: 2 }, 2, ordered().slice(2, 4)],
    ];
    for (const [input, position, ids] of windows) {
      const result = await engine.mail.queryMessages(owner.actor, session, source, input);
      assert.equal(result.position, position);
      assert.deepEqual(result.ids, ids);
    }
    const asc = await engine.mail.queryMessages(owner.actor, session, source, {
      sort: [{ property: "receivedAt", isAscending: true }],
      limit: null,
    });
    assert.deepEqual(asc.ids, ordered(rows, true));
    const uuid = await engine.mail.queryMessages(owner.actor, session, source, {
      sort: [],
      limit: null,
    });
    assert.deepEqual(uuid.ids, [...allIds].sort(lexical));
    const sentAt = { a: "2024", b: "2025", c: "2023" };
    const sorts: [MessageQuery, (row: Row) => string | number][] = [
      [{ sort: [{ property: "size", isAscending: false }] }, (row) => row.size],
      [{ sort: [{ property: "sentAt", isAscending: false }] }, (row) => sentAt[row.kind]],
      [
        { sort: [{ property: "hasKeyword", keyword: "$flagged", isAscending: false }] },
        (row) => Number(row.flagged),
      ],
      [
        { sort: [{ property: "allInThreadHaveKeyword", keyword: "$seen", isAscending: false }] },
        (row) => Number(row.kind === "b"),
      ],
      [
        {
          sort: [{ property: "someInThreadHaveKeyword", keyword: "$flagged", isAscending: false }],
        },
        (row) => Number(row.kind === "a"),
      ],
    ];
    for (const [input, value] of sorts) {
      const result = await engine.mail.queryMessages(owner.actor, session, source, {
        ...input,
        limit: null,
      });
      const expected = [...rows]
        .sort(
          (a, b) =>
            (value(a) === value(b) ? 0 : value(a) > value(b) ? -1 : 1) || lexical(a.id, b.id),
        )
        .map((row) => row.id);
      assert.deepEqual(result.ids, expected);
    }
    const collapsed = await engine.mail.queryMessages(owner.actor, session, source, {
      collapseThreads: true,
      calculateTotal: true,
      limit: null,
    });
    const representatives = ordered().filter((id) => {
      const row = rows.find((item) => item.id === id);
      assert(row);
      return ordered(rows.filter((item) => item.threadId === row.threadId))[0] === id;
    });
    assert.deepEqual(collapsed.ids, representatives);
    assert.equal(collapsed.total, 3);
    const flagged = rows.find((row) => row.flagged);
    assert(flagged);
    const filteredFirst = await engine.mail.queryMessages(owner.actor, session, source, {
      collapseThreads: true,
      filter: { hasKeyword: "$flagged" },
      limit: null,
    });
    assert.deepEqual(filteredFirst.ids, [flagged.id]);
    const page = await engine.mail.getMailboxPage(owner.actor, session, source, inbox.id);
    assert.equal(page.query.total, 2);
    assert.equal(page.list.length, 2);
    const alpha = page.list.find((row) => row.subject === "Alpha query");
    const beta = page.list.find((row) => row.subject === "Beta query");
    assert(alpha && beta);
    assert.equal(alpha.keywords.$seen, true);
    assert.equal(alpha.keywords.$flagged, undefined);
    assert.deepEqual(page.flags[alpha.threadId], { unread: true, starred: true });
    assert.deepEqual(page.flags[beta.threadId], { unread: false, starred: false });
    assert.equal(page.threads.list.find((row) => row.id === alpha.threadId)?.emailIds.length, 55);
    const readerSession = await engine.mail.session(reader.actor);
    assert.deepEqual(
      (await engine.mail.queryMessages(reader.actor, readerSession, source, { limit: null })).ids,
      all.ids,
    );
    for (const kind of ["a", "b", "c"] as const) {
      const row = rows.find((item) => item.kind === kind);
      assert(row);
      const email = (await engine.mail.getMessageSummaries(owner.actor, session, source, [row.id]))
        .list[0];
      assert(email);
      const raw = Buffer.from(
        await (
          await engine.mail.download(owner.actor, session, source, email.blobId)
        ).arrayBuffer(),
      );
      assert.equal(digest(raw), digest(raws[kind]));
    }
    const firstAnchor = all.ids[0];
    assert(firstAnchor);
    const nativeFailures: [Record<string, Json>, string][] = [
      [{ sortAsTree: false }, "invalidArguments"],
      [{ collapseThreads: null }, "invalidArguments"],
      [{ accountId: source.replaceAll("-", "") }, "accountNotFound"],
      [{ anchor: firstAnchor.replaceAll("-", "") }, "anchorNotFound"],
      [{ filter: { body: "unsupported" } }, "unsupportedFilter"],
      [{ sort: [{ property: "subject" }] }, "unsupportedSort"],
      [{ sort: [{ property: "size", collation: false }] }, "invalidArguments"],
    ];
    for (const [args, code] of nativeFailures) {
      const tuple = await rawCall("Email/query", { accountId: source, ...args });
      assert.equal(tuple[0], "error");
      assert.equal(tuple[1].type, code);
    }
    for (const sinceQueryState of [all.queryState, "", "bounded-unknown"]) {
      const tuple = await rawCall("Email/queryChanges", {
        accountId: source,
        sinceQueryState,
        maxChanges: 0,
      });
      assert.equal(tuple[0], "error");
      assert.equal(tuple[1].type, "cannotCalculateChanges");
    }
    const malformed = await rawCall("Email/queryChanges", {
      accountId: source,
      sinceQueryState: all.queryState,
      position: null,
    });
    assert.equal(malformed[1].type, "invalidArguments");
    assert.deepEqual(await snapshots(), baseline);
    assert.equal(
      (
        await engine.mail.queryMessages(owner.actor, session, source, {
          calculateTotal: true,
          limit: null,
        })
      ).queryState,
      all.queryState,
    );

    // A deletion between query and Get is legitimate: ordered query IDs and
    // current Get/notFound form a complete partition, not one atomic snapshot.
    const doomed = all.ids[0];
    assert(doomed && allIds.includes(doomed));
    const guard = (await engine.mail.getMessageSummaries(owner.actor, session, source, [])).state;
    const batch = await engine.mail.call(owner.actor, session, [
      ["Email/query", { accountId: source, limit: 2 }, "selected"],
      ["Email/set", { accountId: source, ifInState: guard, destroy: [doomed] }, "delete"],
      [
        "Email/get",
        {
          accountId: source,
          "#ids": { resultOf: "selected", name: "Email/query", path: "/ids" },
          properties: ["id", "threadId"],
        },
        "current",
      ],
    ]);
    assert.equal(batch.methodResponses[0]?.[0], "Email/query");
    assert.equal(batch.methodResponses[1]?.[0], "Email/set");
    assert.equal(batch.methodResponses[2]?.[0], "Email/get");
    const selected = nativeQuery.parse(batch.methodResponses[0]?.[1]),
      current = selectedGet.parse(batch.methodResponses[2]?.[1]);
    assert.deepEqual(selected.ids, all.ids.slice(0, 2));
    assert.deepEqual(current.notFound, [doomed]);
    assert.deepEqual(
      new Set([...current.list.map((row) => row.id), ...current.notFound]),
      new Set(selected.ids),
    );
    const now = await engine.mail.getMessageSummaries(owner.actor, session, source, selected.ids);
    assert.deepEqual(now.notFound, [doomed]);
    const after = await engine.mail.queryMessages(owner.actor, session, source, {
      limit: null,
      calculateTotal: true,
    });
    assert.equal(after.total, 60);
    assert.notEqual(after.queryState, all.queryState);
    await engine.management.access.replace(
      tenant,
      source,
      reader.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const afterAcl = await snapshots();
    await assert.rejects(
      engine.mail.queryMessages(reader.actor, readerSession, source),
      errorCode("accountNotFound"),
    );
    const denied = await engine.mail.call(reader.actor, readerSession, [
      ["Email/queryChanges", { accountId: source, sinceQueryState: "unknown" }, "denied"],
    ]);
    assert.equal(denied.methodResponses[0]?.[1].type, "accountNotFound");
    assert.deepEqual(await snapshots(), afterAcl);
    await engine.management.access.replace(
      tenant,
      source,
      reader.principal,
      { read: true, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    assert.equal(
      (
        await engine.mail.queryMessages(reader.actor, readerSession, source, {
          calculateTotal: true,
          limit: 0,
        })
      ).total,
      60,
    );
  } finally {
    await engine.management.tenants.upsert(
      key,
      { active: false, displayName: "Synthetic query boundary" },
      randomUUID(),
    );
  }
});
