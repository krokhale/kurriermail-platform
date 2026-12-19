import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError, JMAP_CORE, JMAP_PREVIEW, type Json } from "@kurrier/engine";
import { z } from "zod";
import { engineClient } from "../lib/helpers/engine/client";

const itemError = z.object({ type: z.string(), properties: z.array(z.string()).optional() });
const nativeSet = z.object({
  accountId: z.uuid(),
  oldState: z.string().nullable(),
  newState: z.string(),
  created: z.null(),
  notCreated: z.null(),
  updated: z.record(z.string(), z.null()).nullable(),
  notUpdated: z.record(z.string(), itemError).nullable(),
  destroyed: z.array(z.string()).nullable(),
  notDestroyed: z.record(z.string(), itemError).nullable(),
});
const digest = (bytes: Buffer) => createHash("sha256").update(bytes).digest("hex");

// Execute only after reviewed candidate handoff. All writes belong to this new
// synthetic tenant; no submissions, reconstruction, old-tenant grants or sends.
test("actual SDK update/destroy boundary preserves partial items, references, bytes and current rights", async () => {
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
      { active: true, displayName: "Synthetic message-set boundary" },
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
        "source",
        { active: true, displayName: "Mutations" },
        randomUUID(),
      )
    ).resource.id;
    const other = (
      await engine.management.accounts.upsert(
        tenant,
        "other",
        { active: true, displayName: "Foreign folders" },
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
    const session = await engine.mail.session(owner.actor),
      peerSession = await engine.mail.session(reader.actor);
    z.object({ maxObjectsInSet: z.literal(100) }).parse(session.capabilities[JMAP_CORE]);
    const preview = z
      .object({
        supportedMethods: z.array(z.string()),
        features: z.object({ mailWrite: z.literal(true) }),
      })
      .parse(session.capabilities[JMAP_PREVIEW]);
    assert(preview.supportedMethods.includes("Email/set"));
    const raw = async (args: Record<string, Json>, createdIds?: Record<string, string>) => {
      const response = await engine.mail.call(
        owner.actor,
        session,
        [["Email/set", { accountId: source, ...args }, "set"]],
        createdIds ? { createdIds } : {},
      );
      assert.equal(response.methodResponses.length, 1);
      const tuple = response.methodResponses[0];
      assert(tuple);
      assert.equal(tuple[2], "set");
      return tuple;
    };
    const set = async (args: Record<string, Json>, createdIds?: Record<string, string>) => {
      const tuple = await raw(args, createdIds);
      assert.equal(tuple[0], "Email/set");
      const value = nativeSet.parse(tuple[1]);
      assert.equal(value.accountId, source);
      return value;
    };
    const rejects = async (
      args: Record<string, Json>,
      code: string,
      createdIds?: Record<string, string>,
    ) => {
      const tuple = await raw(args, createdIds);
      assert.equal(tuple[0], "error");
      assert.equal(tuple[1].type, code);
    };
    // Behavioral boundary check before folder creation or uploads.
    const empty = await engine.mail.getMessageSummaries(owner.actor, session, source, []);
    const noOp = await set({ ifInState: empty.state, create: null, update: null, destroy: null });
    assert.equal(noOp.oldState, empty.state);
    assert.equal(noOp.newState, empty.state);
    for (const field of [
      "created",
      "notCreated",
      "updated",
      "notUpdated",
      "destroyed",
      "notDestroyed",
    ] as const)
      assert.equal(noOp[field], null);

    const boxes = await engine.mail.getMailboxes(owner.actor, session, source);
    const inbox = boxes.list.find((box) => box.role === "inbox");
    const foreignInbox = (await engine.mail.getMailboxes(owner.actor, session, other)).list.find(
      (box) => box.role === "inbox",
    );
    assert(inbox && foreignInbox);
    const made = await engine.mail.setMailboxes(owner.actor, session, source, {
      ifInState: boxes.state,
      create: { extra: { name: "Extra membership" } },
    });
    const extra = made.created?.extra?.id;
    assert(extra);
    const mime = Buffer.from(
      `From: sender@example.invalid\r\nTo: reader@example.invalid\r\nSubject: Mutation boundary ${key}\r\nMessage-ID: <mutation-${key}@example.invalid>\r\n\r\nExact original bytes.\r\n`,
    );
    const upload = await engine.mail.upload(owner.actor, session, source, mime);
    const entries = Object.fromEntries(
      ["a", "b", "c", "d"].map((name) => [
        name,
        {
          blobId: upload.blobId,
          mailboxIds: { [inbox.id]: true as const },
          keywords: { Kept: true as const, $seen: true as const },
        },
      ]),
    );
    const imported = await engine.mail.importMessages(owner.actor, session, source, entries);
    const a = imported.created?.a,
      b = imported.created?.b,
      c = imported.created?.c,
      d = imported.created?.d;
    assert(a && b && c && d);
    const ids = [a.id, b.id, c.id, d.id];
    const snapshot = () => engine.mail.getMessageSummaries(owner.actor, session, source, ids);
    const bytes = async (blobId: string) =>
      Buffer.from(
        await (await engine.mail.download(owner.actor, session, source, blobId)).arrayBuffer(),
      );
    const before = await snapshot(),
      originals = new Map(before.list.map((row) => [row.id, row]));
    assert.equal(before.list.length, 4);
    for (const row of before.list) assert.equal(digest(await bytes(row.blobId)), digest(mime));
    const missing = randomUUID(),
      missingDestroy = randomUUID();
    const mixed = await set({
      ifInState: before.state,
      update: {
        [a.id]: { "keywords/raw/compat": true, [`mailboxIds/${extra}`]: true },
        [b.id]: { "keywords/SHOULD_NOT_APPEAR": true, mailboxIds: { [foreignInbox.id]: true } },
        [c.id]: { "keywords/bad~2": true },
        [missing]: { subject: "Not writable" },
      },
      destroy: [missingDestroy, missingDestroy],
    });
    assert.deepEqual(mixed.updated, { [a.id]: null });
    assert.deepEqual(mixed.notUpdated, {
      [b.id]: { type: "invalidProperties", properties: ["mailboxIds"] },
      [c.id]: { type: "invalidPatch" },
      [missing]: { type: "notFound" },
    });
    assert.equal(mixed.destroyed, null);
    assert.deepEqual(mixed.notDestroyed, { [missingDestroy]: { type: "notFound" } });
    const afterMixed = await snapshot(),
      rows = new Map(afterMixed.list.map((row) => [row.id, row]));
    assert.deepEqual(rows.get(a.id)?.keywords, { Kept: true, $seen: true, "raw/compat": true });
    assert.deepEqual(rows.get(a.id)?.mailboxIds, { [inbox.id]: true, [extra]: true });
    assert.deepEqual(rows.get(b.id), originals.get(b.id));
    assert.deepEqual(rows.get(c.id), originals.get(c.id));
    const changed = await engine.mail.messageChanges(owner.actor, session, source, before.state);
    assert.deepEqual(changed.updated, [a.id]);
    assert.deepEqual(changed.created, []);
    assert.deepEqual(changed.destroyed, []);

    const cleared = await set({ update: { [a.id]: { keywords: null } } });
    assert.deepEqual((await snapshot()).list.find((row) => row.id === a.id)?.keywords, {});
    const clearAgain = await set({
      ifInState: cleared.newState,
      update: { [a.id]: { keywords: null } },
    });
    assert.equal(clearAgain.oldState, clearAgain.newState);
    const decoded = Buffer.from(clearAgain.newState, "base64url").toString("utf8");
    const alias = Buffer.from(decoded.replace(/:(\d+)$/, ":+0$1")).toString("base64url");
    assert.notEqual(alias, clearAgain.newState);
    const aliased = await engine.mail.setMessages(owner.actor, session, source, {
      ifInState: alias,
      update: { [a.id]: {} },
    });
    assert.equal(aliased.oldState, clearAgain.newState);
    assert.equal(aliased.newState, clearAgain.newState);
    const single = await engine.mail.updateMessage(
      owner.actor,
      session,
      source,
      a.id,
      { "keywords/escaped~1slash~0tilde": true },
      aliased.newState,
    );
    assert.deepEqual(single.updated, { [a.id]: null });

    // Reference destination collisions are local, while target-map collisions
    // remain structural method errors. All seed references name this new tenant.
    const collision = await set(
      {
        update: {
          [b.id]: { mailboxIds: { [extra]: true, "#folder": true } },
          [c.id]: { [`mailboxIds/${extra}`]: true, "mailboxIds/#folder": true },
          [d.id]: {},
        },
      },
      { folder: extra },
    );
    assert.deepEqual(collision.updated, { [d.id]: null });
    assert.deepEqual(collision.notUpdated, {
      [b.id]: { type: "invalidProperties", properties: ["mailboxIds"] },
      [c.id]: { type: "invalidPatch" },
    });
    const stable = await snapshot();
    await rejects({ update: { [a.id]: {}, "#same": {} } }, "invalidArguments", { same: a.id });
    await rejects({ accountId: source.replaceAll("-", "") }, "accountNotFound");
    await rejects({ ifInState: before.state, update: { [a.id]: {} } }, "stateMismatch");
    const invalidArgs: Record<string, Json>[] = [
      { update: [] },
      { destroy: [null] },
      { destroy: Array.from({ length: 101 }, () => null) },
      { extra: true },
      { create: [] },
    ];
    for (const args of invalidArgs) await rejects(args, "invalidArguments");
    await rejects({ destroy: Array.from({ length: 101 }, () => missing) }, "requestTooLarge");
    assert.deepEqual(await snapshot(), stable);
    const aliasTarget = a.id.replaceAll("-", "");
    const unknown = await set({ update: { [aliasTarget]: { keywords: {} }, "#unresolved": {} } });
    assert.deepEqual(unknown.notUpdated, {
      [aliasTarget]: { type: "notFound" },
      "#unresolved": { type: "notFound" },
    });
    assert.equal(unknown.oldState, unknown.newState);

    // A prior createdIds map resolves concrete existing targets and destinations.
    const referenced = await set(
      { update: { "#email": { "mailboxIds/#folder": true, "keywords/#folder": true } } },
      { email: b.id, folder: extra },
    );
    assert.deepEqual(referenced.updated, { [b.id]: null });
    const referencedRows = await snapshot();
    assert.equal(referencedRows.list.find((row) => row.id === b.id)?.keywords["#folder"], true);
    const rawDestination = await set({
      update: { [d.id]: { [`mailboxIds/${extra.replaceAll("-", "")}`]: true } },
    });
    assert.deepEqual(rawDestination.updated, { [d.id]: null });
    assert.equal((await snapshot()).list.find((row) => row.id === d.id)?.mailboxIds[extra], true);
    const current = await snapshot();
    const peerBefore = await engine.mail.getMessageSummaries(
      reader.actor,
      peerSession,
      source,
      ids,
    );
    await assert.rejects(
      engine.mail.setMessages(reader.actor, peerSession, source, {
        ifInState: current.state,
        update: { [a.id]: { "keywords/NO_ACCESS": true } },
      }),
      (error) =>
        error instanceof EngineError && ["forbidden", "accountReadOnly"].includes(error.code),
    );
    assert.deepEqual(
      await engine.mail.getMessageSummaries(reader.actor, peerSession, source, ids),
      peerBefore,
    );

    const threadBefore = await engine.mail.getThreads(owner.actor, session, source, [a.threadId]);
    const deletion = await set({
      update: { [b.id]: { "keywords/IGNORED": true } },
      destroy: [b.id, b.id, missing, missing],
    });
    assert.deepEqual(deletion.notUpdated, { [b.id]: { type: "willDestroy" } });
    assert.deepEqual(deletion.destroyed, [b.id]);
    assert.deepEqual(deletion.notDestroyed, { [missing]: { type: "notFound" } });
    const destroyed = await engine.mail.messageChanges(owner.actor, session, source, current.state);
    assert.deepEqual(destroyed.destroyed, [b.id]);
    assert.deepEqual(destroyed.updated, []);
    const threadChanges = await engine.mail.threadChanges(
      owner.actor,
      session,
      source,
      threadBefore.state,
    );
    assert.deepEqual(threadChanges.updated, [a.threadId]);
    const final = await snapshot();
    assert.deepEqual(final.notFound, [b.id]);
    for (const row of final.list) {
      const original = originals.get(row.id);
      assert(original);
      assert.equal(row.threadId, original.threadId);
      assert.equal(row.blobId, original.blobId);
      assert.equal(digest(await bytes(row.blobId)), digest(mime));
    }
    const thread = await engine.mail.getThreads(owner.actor, session, source, [a.threadId]);
    assert.deepEqual(new Set(thread.list[0]?.emailIds), new Set([a.id, c.id, d.id]));
    await engine.management.access.replace(
      tenant,
      source,
      reader.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const postAcl = await snapshot();
    await assert.rejects(
      engine.mail.getMessageSummaries(reader.actor, peerSession, source, ids),
      (error) =>
        error instanceof EngineError && ["forbidden", "accountNotFound"].includes(error.code),
    );
    await assert.rejects(
      engine.mail.setMessages(reader.actor, peerSession, source, {
        ifInState: postAcl.state,
        destroy: [a.id],
      }),
      (error) =>
        error instanceof EngineError && ["forbidden", "accountNotFound"].includes(error.code),
    );
    assert.deepEqual(await snapshot(), postAcl);
    await engine.management.access.replace(
      tenant,
      source,
      reader.principal,
      { read: true, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    assert.deepEqual(
      await engine.mail.getMessageSummaries(reader.actor, peerSession, source, ids),
      await snapshot(),
    );
  } finally {
    await engine.management.tenants.upsert(
      key,
      { active: false, displayName: "Synthetic message-set boundary" },
      randomUUID(),
    );
  }
});
