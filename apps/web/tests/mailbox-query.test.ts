import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError, JMAP_MAIL, JMAP_PREVIEW, type MailboxSetInput } from "@kurrier/engine";
import { z } from "zod";
import { engineClient } from "../lib/helpers/engine/client";

const digest = (bytes: Buffer) => createHash("sha256").update(bytes).digest("hex");
const sameIds = (actual: string[], expected: string[]) =>
  assert.deepEqual(new Set(actual), new Set(expected));
const errorCode = (code: string) => (error: unknown) =>
  error instanceof EngineError && error.code === code && !error.retryable;

// Run only after the independently reviewed mailbox-query runtime handoff.
test("real mailbox query pages preserve folder, mail and permission boundaries", async () => {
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
      { displayName: "Synthetic mailbox query SDK", active: true },
      randomUUID(),
    )
  ).resource.id;
  try {
    const people = [];
    for (const name of ["owner", "viewer"]) {
      const subject = `${name}-${key}`;
      const principal = (
        await engine.management.principals.upsert(
          subject,
          { authIssuer: issuer, authSubject: subject, active: true },
          randomUUID(),
        )
      ).resource.id;
      await engine.management.members.set(tenant, principal, true, randomUUID());
      people.push({
        principal,
        actor: { tenantId: tenant, authIssuer: issuer, authSubject: subject },
      });
    }
    const owner = people[0],
      viewer = people[1];
    assert(owner && viewer);
    const accounts = [];
    for (const name of ["shared", "other"])
      accounts.push(
        (
          await engine.management.accounts.upsert(
            tenant,
            name,
            { displayName: `Mailbox query ${name}`, active: true },
            randomUUID(),
          )
        ).resource.id,
      );
    const shared = accounts[0],
      other = accounts[1];
    assert(shared && other);
    for (const account of [shared, other])
      await engine.management.access.replace(
        tenant,
        account,
        owner.principal,
        { read: true, modify: true, sendAsAddressIds: [] },
        randomUUID(),
      );
    await engine.management.access.replace(
      tenant,
      shared,
      viewer.principal,
      { read: true, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const session = await engine.mail.session(owner.actor);
    z.object({
      features: z.object({ mailboxQuery: z.literal(true), resultReferences: z.literal(true) }),
      maxMailboxQueryCandidates: z.literal(10000),
      maxMailboxQueryLimit: z.literal(1000),
      maxMailboxQuerySourceBytes: z.literal(8388608),
      maxMailboxQueryWorkBytes: z.literal(67108864),
    }).parse(session.capabilities[JMAP_PREVIEW]);
    assert.equal(Object.hasOwn(session.capabilities, JMAP_MAIL), false);
    const viewerSession = await engine.mail.session(viewer.actor);
    const initial = await engine.mail.getMailboxes(owner.actor, session, shared);
    const otherInitial = await engine.mail.getMailboxes(owner.actor, session, other);
    const inbox = initial.list.find((folder) => folder.role === "inbox");
    const foreign = otherInitial.list.find((folder) => folder.role === "inbox");
    assert(inbox && foreign && initial.list.length === 5);
    const create: NonNullable<MailboxSetInput["create"]> = {
      alphaRoot: { name: "Alpha" },
      alphaLeaf: { name: "Needle", parentId: "#alphaRoot" },
      betaRoot: { name: "Beta" },
      betaLeaf: { name: "Needle", parentId: "#betaRoot" },
      nfc: { name: "École" },
      nfd: { name: "E\u0301cole" },
      upper: { name: "Case" },
      lower: { name: "case" },
      literal: { name: "Percent_100%" },
    };
    for (let n = 0; n < 91; n++)
      create[`filler_${n}`] = { name: `Folder ${String(n).padStart(3, "0")}` };
    const made = await engine.mail.setMailboxes(owner.actor, session, shared, {
      ifInState: initial.state,
      create,
    });
    assert.equal(Object.keys(made.created ?? {}).length, 100);
    assert.deepEqual(Object.keys(made.notCreated ?? {}), []);
    const folderId = (name: string) => {
      const id = made.created?.[name]?.id;
      assert(id);
      return id;
    };
    const alphaRoot = folderId("alphaRoot"),
      alphaLeaf = folderId("alphaLeaf");
    const betaRoot = folderId("betaRoot"),
      betaLeaf = folderId("betaLeaf");
    const knownIds = [
      ...initial.list.map((folder) => folder.id),
      ...Object.values(made.created ?? {}).map((folder) => folder.id),
    ];
    const original = Buffer.from(
      `From: fixture@example.invalid\r\nSubject: Mailbox query bytes\r\nMessage-ID: <mailbox-query-${key}@example.invalid>\r\n\r\nQuery fixture.\r\n`,
    );
    const upload = await engine.mail.upload(owner.actor, session, shared, original);
    const imported = await engine.mail.importMessages(owner.actor, session, shared, {
      source: { blobId: upload.blobId, mailboxIds: { [alphaLeaf]: true } },
    });
    const message = imported.created?.source;
    assert(message);
    const snapshot = async () => ({
      folders: [
        await engine.mail.getMailboxes(owner.actor, session, shared, knownIds.slice(0, 100)),
        await engine.mail.getMailboxes(owner.actor, session, shared, knownIds.slice(100)),
      ],
      message: await engine.mail.getMessageSummaries(owner.actor, session, shared, [message.id]),
      thread: await engine.mail.getThreads(owner.actor, session, shared, [message.threadId]),
      other: await engine.mail.getMailboxes(owner.actor, session, other),
      rawHash: digest(
        Buffer.from(
          await (
            await engine.mail.download(owner.actor, session, shared, message.blobId)
          ).arrayBuffer(),
        ),
      ),
    });
    const before = await snapshot(),
      mailboxState = before.folders[0]?.state;
    assert(mailboxState);
    assert.equal(before.rawHash, digest(original));
    await assert.rejects(
      engine.mail.getMailboxes(owner.actor, session, shared),
      errorCode("requestTooLarge"),
    );
    const all = await engine.mail.queryMailboxes(owner.actor, session, shared, {
      calculateTotal: true,
    });
    assert.equal(all.total, 105);
    assert.equal(all.limit, 1000);
    sameIds(all.ids, knownIds);
    assert.equal(all.canCalculateChanges, false);
    const pages = [];
    for (const position of [0, 100])
      pages.push(
        await engine.mail.getMailboxListPage(owner.actor, session, shared, {
          position,
          limit: 100,
          calculateTotal: true,
        }),
      );
    assert.deepEqual(
      pages.flatMap((page) => page.query.ids),
      all.ids,
    );
    for (const page of pages) {
      assert.equal(page.query.queryState, all.queryState);
      assert.equal(page.query.limit, undefined);
      assert.equal(page.mailboxes.state, mailboxState);
      sameIds(
        page.mailboxes.list.map((folder) => folder.id),
        page.query.ids,
      );
      assert.deepEqual(page.mailboxes.notFound, []);
    }
    const zero = await engine.mail.getMailboxListPage(owner.actor, session, shared, { limit: 0 });
    assert.deepEqual(zero.query.ids, []);
    assert.deepEqual(zero.mailboxes.list, []);
    assert.equal(zero.mailboxes.state, mailboxState);
    const nullable = await engine.mail.queryMailboxes(owner.actor, session, shared, {
      filter: null,
      sort: null,
      limit: null,
    });
    assert.deepEqual(nullable.ids, all.ids);
    assert.equal(nullable.limit, 1000);
    assert.equal(nullable.total, undefined);
    const query = (input: Parameters<typeof engine.mail.queryMailboxes>[3]) =>
      engine.mail.queryMailboxes(owner.actor, session, shared, input);
    sameIds(
      (await query({ filter: { parentId: null } })).ids,
      knownIds.filter((id) => id !== alphaLeaf && id !== betaLeaf),
    );
    assert.deepEqual((await query({ filter: { parentId: alphaRoot } })).ids, [alphaLeaf]);
    assert.deepEqual((await query({ filter: { parentId: foreign.id } })).ids, []);
    sameIds(
      (await query({ filter: { role: null, hasAnyRole: false } })).ids,
      Object.values(made.created ?? {}).map((folder) => folder.id),
    );
    sameIds(
      (await query({ filter: { hasAnyRole: true } })).ids,
      initial.list.map((folder) => folder.id),
    );
    assert.deepEqual((await query({ filter: { role: "inbox" } })).ids, [inbox.id]);
    assert.deepEqual((await query({ filter: { role: "INBOX" } })).ids, []);
    assert.deepEqual((await query({ filter: { isSubscribed: false } })).ids, []);
    assert.deepEqual((await query({ filter: { isSubscribed: true } })).ids, all.ids);
    assert.deepEqual(
      (await query({ filter: { name: "éCO" } })).ids,
      [folderId("nfc"), folderId("nfd")].sort(),
    );
    assert.deepEqual(
      (await query({ filter: { name: "Case" } })).ids,
      [folderId("upper"), folderId("lower")].sort(),
    );
    assert.deepEqual((await query({ filter: { name: "%" } })).ids, [folderId("literal")]);
    assert.deepEqual((await query({ filter: { name: "' OR 1=1--" } })).ids, []);
    sameIds(
      (
        await query({
          filter: { operator: "OR", conditions: [{ parentId: alphaRoot }, { role: "inbox" }] },
        })
      ).ids,
      [alphaLeaf, inbox.id],
    );
    const treeBefore = await query({ filter: { name: "Needle" }, sortAsTree: true });
    assert.deepEqual(treeBefore.ids, [alphaLeaf, betaLeaf]);
    assert.deepEqual((await query({ filter: { name: "Needle" }, filterAsTree: true })).ids, []);
    assert.deepEqual(
      (
        await query({
          filter: { operator: "OR", conditions: [{ name: "Alpha" }, { name: "Needle" }] },
          filterAsTree: true,
        })
      ).ids,
      [alphaRoot, alphaLeaf],
    );
    assert.deepEqual(
      (
        await query({
          filter: {
            operator: "OR",
            conditions: [{ name: "Alpha" }, { name: "Beta" }, { name: "Needle" }],
          },
          sortAsTree: true,
          sort: [{ property: "name", isAscending: false }],
        })
      ).ids,
      [betaRoot, betaLeaf, alphaRoot, alphaLeaf],
    );
    assert.deepEqual(
      (
        await query({
          sort: [{ property: "sortOrder", collation: "ignored-number" }, { property: "name" }],
        })
      ).ids,
      all.ids,
    );
    const anchor = all.ids[3];
    assert(anchor);
    const anchored = await query({
      anchor,
      anchorOffset: -2,
      position: Number.MAX_SAFE_INTEGER,
      limit: 2,
    });
    assert.equal(anchored.position, 1);
    assert.deepEqual(anchored.ids, all.ids.slice(1, 3));
    const last = await query({ position: -1, limit: 1, calculateTotal: true });
    assert.equal(last.position, 104);
    assert.deepEqual(last.ids, all.ids.slice(-1));
    assert.deepEqual((await query({ position: Number.MAX_SAFE_INTEGER })).ids, []);
    await assert.rejects(query({ anchor: foreign.id }), errorCode("anchorNotFound"));
    const laterAnchor = all.ids[1];
    assert(laterAnchor);
    await assert.rejects(
      query({ anchor: laterAnchor, anchorOffset: Number.MAX_SAFE_INTEGER }),
      errorCode("invalidArguments"),
    );
    await assert.rejects(
      query({ sort: [{ property: "name", collation: "unsupported" }] }),
      errorCode("unsupportedSort"),
    );
    const wire = await engine.mail.call(owner.actor, session, [
      ["Mailbox/query", { accountId: shared, filter: { unknown: true } }, "filter"],
      ["Mailbox/query", { accountId: shared, collapseThreads: false }, "wrong"],
      ["Mailbox/query", { accountId: shared, filter: { parentId: "unknown_token" } }, "missing"],
      ["Mailbox/queryChanges", { accountId: shared, sinceQueryState: all.queryState }, "resync"],
      [
        "Mailbox/queryChanges",
        { accountId: shared, sinceQueryState: all.queryState, sortAsTree: false },
        "tree",
      ],
    ]);
    const response = (id: string, method: string) => {
      const matches = wire.methodResponses.filter((row) => row[2] === id);
      assert.equal(matches.length, 1);
      const value = matches[0];
      assert(value);
      assert.equal(value[0], method);
      return value[1];
    };
    assert.equal(response("filter", "error").type, "unsupportedFilter");
    assert.equal(response("wrong", "error").type, "invalidArguments");
    assert.deepEqual(response("missing", "Mailbox/query").ids, []);
    assert.equal(response("resync", "error").type, "cannotCalculateChanges");
    assert.equal(response("tree", "error").type, "invalidArguments");
    assert.deepEqual(await snapshot(), before);
    const noChanges = await engine.mail.mailboxChanges(owner.actor, session, shared, mailboxState);
    assert.deepEqual([noChanges.created, noChanges.updated, noChanges.destroyed], [[], [], []]);
    const viewerPage = await engine.mail.getMailboxListPage(viewer.actor, viewerSession, shared, {
      limit: 100,
    });
    assert.deepEqual(viewerPage.query.ids, all.ids.slice(0, 100));
    assert(
      viewerPage.mailboxes.list.every(
        (folder) => folder.myRights.mayReadItems && !folder.myRights.mayAddItems,
      ),
    );

    // Selected new-scope writes verify query invalidation and hierarchy changes.
    const renamed = await engine.mail.setMailboxes(owner.actor, session, shared, {
      ifInState: mailboxState,
      update: { [alphaRoot]: { name: "Zulu" } },
    });
    const movedOrder = await query({ filter: { name: "Needle" }, sortAsTree: true });
    assert.notEqual(movedOrder.queryState, treeBefore.queryState);
    assert.deepEqual(movedOrder.ids, [betaLeaf, alphaLeaf]);
    const reparented = await engine.mail.setMailboxes(owner.actor, session, shared, {
      ifInState: renamed.newState,
      update: { [alphaLeaf]: { name: "Needle Alpha", parentId: betaRoot } },
    });
    sameIds((await query({ filter: { parentId: betaRoot } })).ids, [alphaLeaf, betaLeaf]);
    const afterHierarchy = await snapshot();
    assert.deepEqual(afterHierarchy.message, before.message);
    assert.deepEqual(afterHierarchy.thread, before.thread);
    assert.equal(afterHierarchy.rawHash, before.rawHash);
    assert.deepEqual(afterHierarchy.other, before.other);
    // An ordered raw batch deterministically deletes a selected empty test folder
    // between query and Get. The reference still selects its now-missing ID.
    const deletedId = folderId("filler_90");
    const deletion = await engine.mail.call(owner.actor, session, [
      [
        "Mailbox/query",
        { accountId: shared, filter: { name: "Folder 090" }, limit: 1 },
        "selected",
      ],
      [
        "Mailbox/set",
        { accountId: shared, ifInState: reparented.newState, destroy: [deletedId] },
        "destroyed",
      ],
      [
        "Mailbox/get",
        {
          accountId: shared,
          "#ids": { resultOf: "selected", name: "Mailbox/query", path: "/ids" },
          properties: ["id"],
        },
        "afterDelete",
      ],
    ]);
    assert.deepEqual(
      deletion.methodResponses.map((row) => [row[0], row[2]]),
      [
        ["Mailbox/query", "selected"],
        ["Mailbox/set", "destroyed"],
        ["Mailbox/get", "afterDelete"],
      ],
    );
    const [selectedResult, destroyResult, getResult] = deletion.methodResponses;
    assert(selectedResult && destroyResult && getResult);
    assert.deepEqual(selectedResult[1].ids, [deletedId]);
    assert.deepEqual(destroyResult[1].destroyed, [deletedId]);
    assert.deepEqual(getResult[1].list, []);
    assert.deepEqual(getResult[1].notFound, [deletedId]);
    const afterDelete = await snapshot();
    assert.deepEqual(afterDelete.message, before.message);
    assert.deepEqual(afterDelete.thread, before.thread);
    assert.equal(afterDelete.rawHash, before.rawHash);
    assert.deepEqual(afterDelete.other, before.other);
    await engine.management.access.replace(
      tenant,
      shared,
      viewer.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const afterAcl = await snapshot();
    await assert.rejects(
      engine.mail.queryMailboxes(viewer.actor, viewerSession, shared),
      errorCode("accountNotFound"),
    );
    await assert.rejects(
      engine.mail.getMailboxListPage(viewer.actor, viewerSession, shared),
      errorCode("accountNotFound"),
    );
    assert.deepEqual(await snapshot(), afterAcl);
  } finally {
    await engine.management.tenants.upsert(
      key,
      { displayName: "Synthetic mailbox query SDK", active: false },
      randomUUID(),
    );
  }
});
