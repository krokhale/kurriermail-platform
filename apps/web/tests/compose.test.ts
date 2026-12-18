import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { setTimeout } from "node:timers/promises";
import { EngineError, type Actor } from "@kurrier/engine";
import { engineClient } from "../lib/helpers/engine/client";
import { listMailboxes } from "../lib/helpers/mail/data";
import { draftIdentity } from "../lib/helpers/mail/draft-identity";

test("real SDK saves/replaces drafts, safely retries, delivers internally and rejects unauthorized or external sending", async () => {
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname,
    "/kurriermail_product_test",
  );
  const engine = await engineClient();
  const suffix = randomUUID();
  const tenant = (
    await engine.management.tenants.upsert(
      suffix,
      { displayName: "Synthetic compose integration", active: true },
      randomUUID(),
    )
  ).resource.id;
  const principal = (
    await engine.management.principals.upsert(
      suffix,
      { authIssuer: "http://127.0.0.1:4120/api/auth", authSubject: suffix, active: true },
      randomUUID(),
    )
  ).resource;
  const actor: Actor = {
    tenantId: tenant,
    authIssuer: "http://127.0.0.1:4120/api/auth",
    authSubject: suffix,
  };
  await engine.management.members.set(tenant, principal.id, true, randomUUID());
  try {
    const source = (
      await engine.management.accounts.upsert(
        tenant,
        "sender",
        { displayName: "Sender", active: true },
        randomUUID(),
      )
    ).resource.id;
    const target = (
      await engine.management.accounts.upsert(
        tenant,
        "recipient",
        { displayName: "Recipient", active: true },
        randomUUID(),
      )
    ).resource.id;
    const from = `sender-${suffix}@example.invalid`,
      to = `recipient-${suffix}@example.invalid`;
    const identity = (
      await engine.management.addresses.upsert(
        tenant,
        "sender",
        { accountId: source, email: from, active: true },
        randomUUID(),
      )
    ).resource.id;
    await engine.management.addresses.upsert(
      tenant,
      "recipient",
      { accountId: target, email: to, active: true },
      randomUUID(),
    );
    for (const account of [source, target])
      await engine.management.access.replace(
        tenant,
        account,
        principal.id,
        { read: true, modify: true, sendAsAddressIds: [] },
        randomUUID(),
      );
    let session = await engine.mail.session(actor);
    assert.equal((await engine.mail.identities(actor, session, source)).length, 0);
    const folders = await listMailboxes(engine, actor, session, source);
    const drafts = folders.find((folder) => folder.role === "drafts")!,
      sent = folders.find((folder) => folder.role === "sent")!;
    const upload = await engine.mail.upload(
      actor,
      session,
      source,
      Buffer.from("Synthetic SDK attachment bytes."),
      "application/octet-stream",
    );
    assert.equal(upload.type, "application/octet-stream");
    const input = {
      identityId: identity,
      from: { email: from, name: "Synthetic sender" },
      to: [{ email: to }],
      bcc: [{ email: to }],
      subject: "Synthetic SDK delivery",
      body: "A real immutable draft body.",
      draftsId: drafts.id,
      mutationId: randomUUID(),
      attachments: [{ blobId: upload.blobId, type: "text/plain", name: "synthetic.txt" }],
    };
    await assert.rejects(
      engine.mail.saveDraft(actor, session, source, input),
      (error) => error instanceof EngineError && error.status >= 400,
    );
    await engine.management.access.replace(
      tenant,
      source,
      principal.id,
      { read: true, modify: true, sendAsAddressIds: [identity] },
      randomUUID(),
    );
    session = await engine.mail.session(actor);
    assert.equal((await engine.mail.identities(actor, session, source))[0]?.id, identity);
    const snapshot = await engine.mail.identities(actor, session, source);
    const frozenSender = draftIdentity(snapshot, snapshot, identity);
    input.from = { email: frozenSender.email, name: frozenSender.name };
    const saved = await engine.mail.saveDraft(actor, session, source, input);
    await engine.management.accounts.upsert(
      tenant,
      "sender",
      { displayName: "Renamed shared sender", active: true },
      randomUUID(),
    );
    const renamed = await engine.mail.identities(actor, session, source);
    assert.notEqual(renamed[0]?.name, frozenSender.name);
    const replaySender = draftIdentity(snapshot, renamed, identity);
    assert.deepEqual(replaySender, frozenSender);
    assert.throws(
      () => draftIdentity(snapshot, [], identity),
      (error) => error instanceof EngineError && error.code === "forbidden",
    );
    assert.deepEqual(
      await engine.mail.saveDraft(actor, session, source, {
        ...input,
        from: { email: replaySender.email, name: replaySender.name },
      }),
      saved,
    );
    assert(saved.state);
    const replacement = {
      ...input,
      body: "Updated shared draft body.",
      mutationId: randomUUID(),
      replaceId: saved.id,
      ifInState: saved.state,
    };
    const updated = await engine.mail.saveDraft(actor, session, source, replacement);
    assert.notEqual(saved.id, updated.id);
    assert.deepEqual(await engine.mail.saveDraft(actor, session, source, replacement), updated);
    const removed = await engine.mail.getMessages(actor, session, source, [saved.id]);
    assert.deepEqual(removed.notFound, [saved.id]);
    const send = {
      emailId: updated.id,
      identityId: identity,
      mutationId: randomUUID(),
      draftsId: drafts.id,
      sentId: sent.id,
    };
    const submissionId = await engine.mail.submit(actor, session, source, send);
    assert.equal(await engine.mail.submit(actor, session, source, send), submissionId);
    let submission = await engine.mail.submission(actor, session, source, submissionId);
    for (
      let attempt = 0;
      submission.kurrierDelivery.status === "queued" && attempt < 50;
      attempt++
    ) {
      await setTimeout(100);
      submission = await engine.mail.submission(actor, session, source, submissionId);
    }
    assert.equal(submission.kurrierDelivery.status, "delivered");
    const inbox = (await listMailboxes(engine, actor, session, target)).find(
      (folder) => folder.role === "inbox",
    )!;
    const received = await engine.mail.queryMessages(actor, session, target, {
      filter: { inMailbox: inbox.id },
    });
    assert.equal(
      received.ids.length,
      1,
      "To+Bcc aliases and explicit retries produce one recipient copy",
    );
    const message = await engine.mail.getMessages(actor, session, target, received.ids, {
      fetchTextBodyValues: true,
    });
    const email = message.list[0]!;
    const wire = await (await engine.mail.download(actor, session, target, email.blobId)).text();
    assert(!/^Bcc:/im.test(wire));
    assert.match(wire, /Updated shared draft body/);
    const outside = await engine.mail.saveDraft(actor, session, source, {
      ...input,
      mutationId: randomUUID(),
      to: [{ email: "outside@example.invalid" }],
      bcc: [],
    });
    await assert.rejects(
      engine.mail.submit(actor, session, source, {
        ...send,
        emailId: outside.id,
        mutationId: randomUUID(),
      }),
      (error) => error instanceof EngineError && error.code === "invalidRecipients",
    );
    const stillDraft = await engine.mail.getMessages(actor, session, source, [outside.id]);
    assert.equal(stillDraft.list[0]?.keywords.$draft, true);
    // Current mail facade: duplicate imports remain distinct, guarded changes/moves
    // preserve IDs and bytes, and revoked actors cannot reuse an old Session.
    const baseline = await engine.mail.getMessages(actor, session, target, []);
    const targetFolders = await engine.mail.getMailboxes(actor, session, target);
    const trash = targetFolders.list.find((folder) => folder.role === "trash")!;
    const raw = Buffer.from(
      "From: Sender <sender@example.invalid>\r\nSubject: Repeated import\r\nMessage-ID: <same@fixture.example.invalid>\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nExact imported bytes.\r\n",
    );
    const uploaded = await engine.mail.upload(actor, session, target, raw);
    const imported = await engine.mail.importMessages(
      actor,
      session,
      target,
      {
        first: { blobId: uploaded.blobId, mailboxIds: { [inbox.id]: true } },
        second: { blobId: uploaded.blobId, mailboxIds: { [inbox.id]: true } },
        rejected: { blobId: `u_${randomUUID()}`, mailboxIds: { [inbox.id]: true } },
      },
      baseline.state,
    );
    const first = imported.created?.first,
      second = imported.created?.second;
    assert(first && second);
    assert.notEqual(first.id, second.id);
    assert.equal(imported.notCreated?.rejected?.type, "notFound");
    const delta = await engine.mail.messageChanges(actor, session, target, baseline.state);
    assert.deepEqual(new Set(delta.created), new Set([first.id, second.id]));
    const flagged = await engine.mail.updateMessage(
      actor,
      session,
      target,
      first.id,
      { "keywords/$flagged": true },
      imported.newState,
    );
    await assert.rejects(
      engine.mail.updateMessage(
        actor,
        session,
        target,
        second.id,
        { "keywords/$seen": true },
        imported.newState,
      ),
      (error) => error instanceof EngineError && error.code === "stateMismatch",
    );
    const moved = await engine.mail.updateMessage(
      actor,
      session,
      target,
      first.id,
      { mailboxIds: { [trash.id]: true } },
      flagged.newState,
    );
    const after = await engine.mail.getMessages(actor, session, target, [first.id, randomUUID()]);
    assert.equal(after.state, moved.newState);
    assert.equal(after.notFound.length, 1);
    assert.equal(after.list[0]?.id, first.id);
    assert.equal(after.list[0]?.keywords.$flagged, true);
    assert.deepEqual(after.list[0]?.mailboxIds, { [trash.id]: true });
    assert.deepEqual(
      Buffer.from(
        await (await engine.mail.download(actor, session, target, first.blobId)).arrayBuffer(),
      ),
      raw,
    );
    const folderDelta = await engine.mail.mailboxChanges(
      actor,
      session,
      target,
      targetFolders.state,
    );
    assert(folderDelta.updated.includes(inbox.id) && folderDelta.updated.includes(trash.id));
    await engine.management.access.replace(
      tenant,
      target,
      principal.id,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    await assert.rejects(
      engine.mail.getMessages(actor, session, target, [first.id]),
      (error) => error instanceof EngineError && error.code === "accountNotFound",
    );
  } finally {
    await engine.management.tenants.upsert(
      suffix,
      { displayName: "Synthetic compose integration", active: false },
      randomUUID(),
    );
  }
});
