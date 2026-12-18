import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { setTimeout } from "node:timers/promises";
import { EngineError, type Actor } from "@kurrier/engine";
import { engineClient } from "../lib/helpers/engine/client";
import { listMailboxes, method } from "../lib/helpers/mail/data";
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
    const removed = await method(engine, actor, session, "Email/get", {
      accountId: source,
      ids: [saved.id],
    });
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
    const received = await method(engine, actor, session, "Email/query", {
      accountId: target,
      filter: { inMailbox: inbox.id },
    });
    assert(Array.isArray(received.ids));
    assert.equal(
      received.ids.length,
      1,
      "To+Bcc aliases and explicit retries produce one recipient copy",
    );
    const message = await method(engine, actor, session, "Email/get", {
      accountId: target,
      ids: received.ids,
      fetchTextBodyValues: true,
    });
    assert(Array.isArray(message.list));
    const email = message.list[0] as { blobId: string };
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
    const stillDraft = await method(engine, actor, session, "Email/get", {
      accountId: source,
      ids: [outside.id],
      properties: ["id", "keywords", "mailboxIds"],
    });
    assert(Array.isArray(stillDraft.list));
    assert.equal(
      (stillDraft.list[0] as { keywords: Record<string, boolean> }).keywords.$draft,
      true,
    );
  } finally {
    await engine.management.tenants.upsert(
      suffix,
      { displayName: "Synthetic compose integration", active: false },
      randomUUID(),
    );
  }
});
