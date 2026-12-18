import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { setTimeout } from "node:timers/promises";
import test from "node:test";
import { engineClient } from "../lib/helpers/engine/client";

test("real SDK groups reverse arrivals, prepares private replies and preserves conversation headers through replacement and delivery", async () => {
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname,
    "/kurriermail_product_test",
  );
  const engine = await engineClient(),
    suffix = randomUUID();
  const tenant = (
    await engine.management.tenants.upsert(
      suffix,
      { displayName: "Synthetic conversation integration", active: true },
      randomUUID(),
    )
  ).resource.id;
  const authIssuer = "http://127.0.0.1:4120/api/auth";
  const actor = { tenantId: tenant, authIssuer, authSubject: suffix };
  const principal = (
    await engine.management.principals.upsert(
      suffix,
      { authIssuer, authSubject: suffix, active: true },
      randomUUID(),
    )
  ).resource.id;
  await engine.management.members.set(tenant, principal, true, randomUUID());
  try {
    const accounts = await Promise.all(
      ["writer", "colleague"].map(async (key) => {
        const id = (
          await engine.management.accounts.upsert(
            tenant,
            key,
            { displayName: key, active: true },
            randomUUID(),
          )
        ).resource.id;
        const email = `${key}-${suffix}@example.invalid`;
        const addressId = (
          await engine.management.addresses.upsert(
            tenant,
            key,
            { accountId: id, email, active: true },
            randomUUID(),
          )
        ).resource.id;
        await engine.management.access.replace(
          tenant,
          id,
          principal,
          { read: true, modify: true, sendAsAddressIds: [addressId] },
          randomUUID(),
        );
        return { id, email, addressId };
      }),
    );
    const [writer, colleague] = accounts as [(typeof accounts)[number], (typeof accounts)[number]];
    const session = await engine.mail.session(actor);
    const folders = await engine.mail.getMailboxes(actor, session, writer.id);
    const inbox = folders.list.find((folder) => folder.role === "inbox")!,
      drafts = folders.list.find((folder) => folder.role === "drafts")!,
      sent = folders.list.find((folder) => folder.role === "sent")!;
    const rootId = `${suffix}.root@fixture.example.invalid`,
      childId = `${suffix}.child@fixture.example.invalid`;
    const importMessage = async (messageId: string, references: string[], receivedAt: string) => {
      const raw = Buffer.from(
        [
          `From: Colleague <${colleague.email}>`,
          `Reply-To: Colleague <${colleague.email}>`,
          `To: Writer <${writer.email}>`,
          `Cc: ${colleague.email.toUpperCase()}`,
          "Bcc: hidden@fixture.example.invalid",
          "Subject: Re: SDK conversation",
          `Message-ID: <${messageId}>`,
          ...(references.length
            ? [`References: ${references.map((id) => `<${id}>`).join(" ")}`]
            : []),
          "Content-Type: text/plain; charset=utf-8",
          "",
          "Synthetic conversation body.",
          "",
        ].join("\r\n"),
      );
      const upload = await engine.mail.upload(actor, session, writer.id, raw);
      const result = await engine.mail.importMessages(actor, session, writer.id, {
        item: { blobId: upload.blobId, mailboxIds: { [inbox.id]: true }, receivedAt },
      });
      assert(result.created?.item);
      return result.created.item;
    };
    const initial = await engine.mail.getThreads(actor, session, writer.id, []);
    const child = await importMessage(childId, [rootId], "2026-12-18T12:00:00Z");
    const root = await importMessage(rootId, [], "2026-12-18T11:00:00Z");
    assert.equal(child.threadId, root.threadId);
    const thread = await engine.mail.getThreads(actor, session, writer.id, [root.threadId]);
    assert.deepEqual(thread.list[0]?.emailIds, [root.id, child.id]);
    assert.deepEqual(
      (await engine.mail.threadChanges(actor, session, writer.id, initial.state)).created,
      [root.threadId],
    );
    const collapsed = await engine.mail.queryMessages(actor, session, writer.id, {
      collapseThreads: true,
      calculateTotal: true,
      limit: 50,
    });
    assert.deepEqual(collapsed.ids, [child.id]);
    assert.equal(collapsed.total, 1);
    const stateBeforeFlags = (await engine.mail.getMessages(actor, session, writer.id, [])).state;
    const rootFlagged = await engine.mail.updateMessage(
      actor,
      session,
      writer.id,
      root.id,
      { "keywords/$flagged": true },
      stateBeforeFlags,
    );
    await engine.mail.updateMessage(
      actor,
      session,
      writer.id,
      child.id,
      { "keywords/$seen": true },
      rootFlagged.newState,
    );
    const mixed = await engine.mail.getMailboxPage(actor, session, writer.id, inbox.id);
    assert.equal(mixed.list[0]?.id, child.id);
    assert.equal(mixed.list[0]?.keywords.$seen, true);
    assert.equal(mixed.list[0]?.keywords.$flagged, undefined);
    assert.deepEqual(
      mixed.flags[root.threadId],
      { unread: true, starred: true },
      "older members must determine conversation cues even when representative is seen/unstarred",
    );
    const clear = await engine.mail.updateMessage(
      actor,
      session,
      writer.id,
      root.id,
      { "keywords/$seen": true, "keywords/$flagged": null },
      mixed.messages.state,
    );
    const readPage = await engine.mail.getMailboxPage(actor, session, writer.id, inbox.id);
    assert.equal(readPage.messages.state, clear.newState);
    assert.deepEqual(readPage.flags[root.threadId], { unread: false, starred: false });
    const negativePosition = await engine.mail.queryMessages(actor, session, writer.id, {
      filter: {
        operator: "AND",
        conditions: [{ inMailbox: inbox.id }, { subject: "SDK conversation" }],
      },
      position: -1,
      sort: [{ property: "receivedAt", isAscending: true }],
      limit: null,
    });
    assert.deepEqual(negativePosition.ids, [child.id]);
    const created = await engine.mail.call(
      actor,
      session,
      [
        [
          "Mailbox/set",
          {
            accountId: writer.id,
            create: {
              child: { name: "Batch child", parentId: "#parent" },
              parent: { name: "Batch parent" },
            },
          },
          "folders",
        ],
      ],
      { createdIds: {} },
    );
    assert(created.createdIds?.parent && created.createdIds?.child);
    const dependentFolder = await engine.mail.getMailboxes(actor, session, writer.id, [
      created.createdIds.child,
    ]);
    assert.equal(dependentFolder.list[0]?.parentId, created.createdIds.parent);
    const reply = await engine.mail.prepareReply(actor, session, writer.id, child.id, true);
    assert.deepEqual(
      reply.to.map((address) => address.email),
      [colleague.email],
    );
    assert.deepEqual(reply.cc, []);
    assert(!JSON.stringify(reply).includes("hidden@"));
    assert.deepEqual(reply.inReplyTo, [childId]);
    assert.deepEqual(reply.references, [rootId, childId]);
    const input = {
      identityId: writer.addressId,
      from: { email: writer.email },
      to: reply.to,
      cc: reply.cc,
      subject: reply.subject,
      body: "A real threaded SDK reply.",
      draftsId: drafts.id,
      mutationId: randomUUID(),
      inReplyTo: reply.inReplyTo,
      references: reply.references,
    };
    const draft = await engine.mail.saveDraft(actor, session, writer.id, input);
    const first = (await engine.mail.getMessages(actor, session, writer.id, [draft.id])).list[0]!;
    assert.equal(first.threadId, root.threadId);
    const replacement = {
      ...input,
      mutationId: randomUUID(),
      body: "Edited threaded SDK reply.",
      replaceId: draft.id,
      ifInState: draft.state,
    };
    const saved = await engine.mail.saveDraft(actor, session, writer.id, replacement);
    assert.deepEqual(await engine.mail.saveDraft(actor, session, writer.id, replacement), saved);
    const last = (await engine.mail.getMessages(actor, session, writer.id, [saved.id])).list[0]!;
    assert.deepEqual(last.messageId, first.messageId);
    assert.deepEqual(last.inReplyTo, [childId]);
    assert.deepEqual(last.references, [rootId, childId]);
    assert.equal(last.threadId, root.threadId);
    const submissionId = await engine.mail.submit(actor, session, writer.id, {
      emailId: saved.id,
      identityId: writer.addressId,
      draftsId: drafts.id,
      sentId: sent.id,
      mutationId: randomUUID(),
    });
    let delivery = await engine.mail.submission(actor, session, writer.id, submissionId);
    for (let i = 0; i < 50 && delivery.kurrierDelivery.status === "queued"; i++) {
      await setTimeout(100);
      delivery = await engine.mail.submission(actor, session, writer.id, submissionId);
    }
    assert.equal(delivery.kurrierDelivery.status, "delivered");
    const recipient = await engine.mail.queryMessages(actor, session, colleague.id);
    assert.equal(recipient.ids.length, 1);
    const copy = (await engine.mail.getMessages(actor, session, colleague.id, recipient.ids))
      .list[0]!;
    assert.deepEqual(copy.messageId, last.messageId);
    assert.deepEqual(copy.references, last.references);
    assert.notEqual(copy.threadId, last.threadId);
  } finally {
    await engine.management.tenants.upsert(
      suffix,
      { displayName: "Synthetic conversation integration", active: false },
      randomUUID(),
    );
  }
});
