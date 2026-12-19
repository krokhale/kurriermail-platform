import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError, JMAP_PREVIEW } from "@kurrier/engine";
import { z } from "zod";
import { engineClient } from "../lib/helpers/engine/client";

const digest = (bytes: Buffer) => createHash("sha256").update(bytes).digest("hex");
const idOnly = z.object({
  accountId: z.uuid(),
  state: z.string(),
  list: z.array(z.object({ id: z.uuid() }).strict()),
  notFound: z.array(z.string()),
});

// Fresh synthetic scope only. Existing writes prepare data; no submission occurs.
test("real bound mail reads preserve complete results, bytes, states and current access", async () => {
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname,
    "/kurriermail_product_test",
  );
  const origin = new URL(process.env.KURRIER_ENGINE_URL ?? "");
  assert(["127.0.0.1", "localhost"].includes(origin.hostname) && origin.pathname === "/");
  const engine = await engineClient(),
    key = randomUUID();
  const tenant = (
    await engine.management.tenants.upsert(
      key,
      { displayName: "Synthetic mail read SDK", active: true },
      randomUUID(),
    )
  ).resource.id;
  try {
    const issuer = process.env.KURRIER_AUTH_ISSUER;
    assert(issuer);
    const people = [];
    for (const name of ["reader", "viewer"]) {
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
    const reader = people[0],
      viewer = people[1];
    assert(reader && viewer);
    const accounts = [];
    for (const name of ["shared", "other"])
      accounts.push(
        (
          await engine.management.accounts.upsert(
            tenant,
            name,
            { displayName: `Read fixture ${name}`, active: true },
            randomUUID(),
          )
        ).resource.id,
      );
    const shared = accounts[0],
      other = accounts[1];
    assert(shared && other);
    const address = (
      await engine.management.addresses.upsert(
        tenant,
        "sender",
        { accountId: shared, email: `sender-${key}@example.invalid`, active: true },
        randomUUID(),
      )
    ).resource.id;
    for (const account of [shared, other]) {
      await engine.management.access.replace(
        tenant,
        account,
        reader.principal,
        { read: true, modify: true, sendAsAddressIds: account === shared ? [address] : [] },
        randomUUID(),
      );
      await engine.management.access.replace(
        tenant,
        account,
        viewer.principal,
        { read: true, modify: false, sendAsAddressIds: [] },
        randomUUID(),
      );
    }
    const session = await engine.mail.session(reader.actor);
    assert(
      z
        .object({ features: z.object({ getAll: z.literal(true) }) })
        .safeParse(session.capabilities[JMAP_PREVIEW]).success,
      "Requires reviewed Get runtime",
    );
    const peerSession = await engine.mail.session(viewer.actor);
    const folders = await engine.mail.getMailboxes(reader.actor, session, shared);
    const otherFolders = await engine.mail.getMailboxes(reader.actor, session, other);
    const inbox = folders.list.find((f) => f.role === "inbox");
    const otherInbox = otherFolders.list.find((f) => f.role === "inbox");
    assert(inbox && otherInbox);
    const original = Buffer.from(
      `From: source@example.invalid\r\nSubject: Bound read fixture\r\nMessage-ID: <root-${key}@example.invalid>\r\n\r\nRoot.\r\n`,
    );
    const reply = Buffer.from(
      `From: source@example.invalid\r\nSubject: Re: Bound read fixture\r\nMessage-ID: <reply-${key}@example.invalid>\r\nReferences: <root-${key}@example.invalid>\r\n\r\nReply.\r\n`,
    );
    const entries: Record<
      string,
      { blobId: string; mailboxIds: Record<string, true>; receivedAt: string }
    > = {};
    for (const [name, raw, receivedAt] of [
      ["root", original, "2026-12-19T01:00:00Z"],
      ["reply", reply, "2026-12-19T01:01:00Z"],
    ] as const) {
      const uploaded = await engine.mail.upload(reader.actor, session, shared, raw);
      entries[name] = { blobId: uploaded.blobId, mailboxIds: { [inbox.id]: true }, receivedAt };
    }
    const imported = await engine.mail.importMessages(reader.actor, session, shared, entries);
    const root = imported.created?.root,
      child = imported.created?.reply;
    assert(root && child && root.threadId === child.threadId);
    const uploaded = await engine.mail.upload(reader.actor, session, other, original);
    const separate = await engine.mail.importMessages(reader.actor, session, other, {
      source: { blobId: uploaded.blobId, mailboxIds: { [otherInbox.id]: true } },
    });
    const foreign = separate.created?.source;
    assert(foreign && foreign.threadId !== root.threadId);
    // Exercise an actual typed null/all overflow without creating 101 messages.
    const fresh = await engine.mail.getMailboxes(reader.actor, session, shared, []);
    const count = 101 - folders.list.length;
    assert(count > 0 && count <= 100);
    const created = await engine.mail.setMailboxes(reader.actor, session, shared, {
      ifInState: fresh.state,
      create: Object.fromEntries(
        Array.from({ length: count }, (_, i) => [`count_${i}`, { name: `Read count ${i} ${key}` }]),
      ),
    });
    assert.equal(Object.keys(created.created ?? {}).length, count);
    assert.deepEqual(Object.keys(created.notCreated ?? {}), []);
    const messageIds = [root.id, child.id],
      folderIds = folders.list.map((f) => f.id);
    const snapshot = async () => ({
      summaries: await engine.mail.getMessageSummaries(reader.actor, session, shared, messageIds),
      messages: await engine.mail.getMessages(reader.actor, session, shared, messageIds, {
        fetchAllBodyValues: true,
      }),
      threads: await engine.mail.getThreads(reader.actor, session, shared, [root.threadId]),
      mailboxes: await engine.mail.getMailboxes(reader.actor, session, shared, folderIds),
      structure: await engine.mail.getMessageStructure(reader.actor, session, shared, root.id),
      rawHash: digest(
        Buffer.from(
          await (
            await engine.mail.download(reader.actor, session, shared, root.blobId)
          ).arrayBuffer(),
        ),
      ),
    });
    const before = await snapshot(),
      missing = randomUUID();
    assert.equal(before.rawHash, digest(original));
    assert.deepEqual(before.threads.list[0]?.emailIds, messageIds);
    const selected = await engine.mail.getMessageSummaries(reader.actor, session, shared, [
      root.id,
      missing,
      root.id,
      foreign.id,
    ]);
    assert.deepEqual(
      selected.list.map((m) => m.id),
      [root.id],
    );
    assert.deepEqual(selected.notFound, [missing, foreign.id]);
    assert(!("bodyValues" in selected.list[0]));
    const full = await engine.mail.getMessages(
      reader.actor,
      session,
      shared,
      [root.id, missing, root.id, foreign.id],
      { fetchAllBodyValues: true },
    );
    assert.deepEqual(
      full.list.map((m) => m.id),
      [root.id],
    );
    assert.deepEqual(full.notFound, [missing, foreign.id]);
    const selectedThreads = await engine.mail.getThreads(reader.actor, session, shared, [
      root.threadId,
      missing,
      root.threadId,
      foreign.threadId,
    ]);
    assert.deepEqual(
      selectedThreads.list.map((m) => m.id),
      [root.threadId],
    );
    assert.deepEqual(selectedThreads.notFound, [missing, foreign.threadId]);
    const selectedFolders = await engine.mail.getMailboxes(reader.actor, session, shared, [
      inbox.id,
      missing,
      inbox.id,
      otherInbox.id,
    ]);
    assert.deepEqual(
      selectedFolders.list.map((m) => m.id),
      [inbox.id],
    );
    assert.deepEqual(selectedFolders.notFound, [missing, otherInbox.id]);
    assert.deepEqual(
      (await engine.mail.getMessageStructure(reader.actor, session, shared, foreign.id)).notFound,
      [foreign.id],
    );
    const tree = before.structure.list[0]?.bodyStructure;
    assert(tree?.blobId);
    const part = Buffer.from(
      await (
        await engine.mail.downloadPart(reader.actor, session, shared, tree.blobId, {
          name: "root.txt",
          type: "application/octet-stream",
        })
      ).arrayBuffer(),
    );
    assert.deepEqual(part, Buffer.from("Root.\r\n"));
    for (const result of [
      await engine.mail.getMessageSummaries(reader.actor, session, shared, []),
      await engine.mail.getMessages(reader.actor, session, shared, []),
      await engine.mail.getThreads(reader.actor, session, shared, []),
      await engine.mail.getMailboxes(reader.actor, session, shared, []),
    ]) {
      assert.deepEqual(result.list, []);
      assert.deepEqual(result.notFound, []);
    }
    const identities = await engine.mail.getIdentities(reader.actor, session, shared, [
      address,
      missing,
      address,
    ]);
    assert.deepEqual(
      identities.list.map((i) => i.id),
      [address],
    );
    assert.deepEqual(identities.notFound, [missing]);
    const jobs = await engine.mail.getSubmissions(viewer.actor, peerSession, shared, [
      missing,
      missing,
    ]);
    assert.deepEqual(jobs.list, []);
    assert.deepEqual(jobs.notFound, [missing]);
    await assert.rejects(
      engine.mail.getIdentities(viewer.actor, peerSession, shared),
      (error) => error instanceof EngineError && error.code === "forbidden",
    );
    await assert.rejects(
      engine.mail.getMailboxes(reader.actor, session, shared),
      (error) =>
        error instanceof EngineError && error.code === "requestTooLarge" && !error.retryable,
    );
    const aliases = [root.threadId.toUpperCase(), root.threadId.replaceAll("-", "")].filter(
      (id) => id !== root.threadId,
    );
    const wire = await engine.mail.call(reader.actor, session, [
      ["Email/get", { accountId: shared, ids: null, properties: ["id"] }, "allEmails"],
      ["Thread/get", { accountId: shared, ids: null, properties: [] }, "allThreads"],
      [
        "Mailbox/get",
        { accountId: shared, ids: Array.from({ length: 101 }, () => inbox.id) },
        "large",
      ],
      ["Email/get", { accountId: shared, ids: ["unknown_token"], properties: [] }, "unknown"],
      ["Thread/get", { accountId: shared, ids: aliases, properties: [] }, "aliases"],
    ]);
    const response = (id: string, method: string) => {
      const matches = wire.methodResponses.filter((m) => m[2] === id);
      assert.equal(matches.length, 1);
      const value = matches[0];
      assert(value);
      assert.equal(value[0], method);
      return value;
    };
    const allEmails = idOnly.parse(response("allEmails", "Email/get")[1]);
    assert.equal(allEmails.accountId, shared);
    assert.deepEqual(new Set(allEmails.list.map((m) => m.id)), new Set(messageIds));
    assert.deepEqual(allEmails.notFound, []);
    assert.deepEqual(idOnly.parse(response("allThreads", "Thread/get")[1]).list, [
      { id: root.threadId },
    ]);
    assert.equal(response("large", "error")[1].type, "requestTooLarge");
    assert.deepEqual(idOnly.parse(response("unknown", "Email/get")[1]).notFound, ["unknown_token"]);
    assert.deepEqual(idOnly.parse(response("aliases", "Thread/get")[1]).notFound, aliases);
    assert.deepEqual(
      await snapshot(),
      before,
      "Reads/errors must not change message/mailbox/thread views",
    );
    const partAfter = Buffer.from(
      await (
        await engine.mail.downloadPart(reader.actor, session, shared, tree.blobId, {
          name: "root.txt",
          type: "application/octet-stream",
        })
      ).arrayBuffer(),
    );
    assert.equal(digest(partAfter), digest(part));
    await engine.management.access.replace(
      tenant,
      shared,
      viewer.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    // Take peer/owner baselines after the ACL mutation, not before it.
    const ownerAfterAcl = await snapshot();
    const peerOther = await engine.mail.getMailboxes(viewer.actor, peerSession, other, [
      otherInbox.id,
    ]);
    await assert.rejects(
      engine.mail.getMessageSummaries(viewer.actor, peerSession, shared, [root.id]),
      (error) => error instanceof EngineError && error.code === "accountNotFound",
    );
    assert.deepEqual(
      await engine.mail.getMailboxes(viewer.actor, peerSession, other, [otherInbox.id]),
      peerOther,
    );
    assert.deepEqual(await snapshot(), ownerAfterAcl);
    assert.deepEqual((await engine.mail.getSubmissions(reader.actor, session, shared)).list, []);
  } finally {
    await engine.management.tenants.upsert(
      key,
      { displayName: "Synthetic mail read SDK", active: false },
      randomUUID(),
    );
  }
});
