import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError } from "@kurrier/engine";
import { engineClient } from "../lib/helpers/engine/client";

// Synthetic new tenant only; imports raw bytes and never submits mail.
test("real guarded bulk mail writes preserve shared flags, bytes, partial outcomes and current access", async () => {
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname,
    "/kurriermail_product_test",
  );
  assert(
    ["127.0.0.1", "localhost"].includes(new URL(process.env.KURRIER_ENGINE_URL ?? "").hostname),
  );
  const engine = await engineClient(),
    key = randomUUID();
  const tenant = (
    await engine.management.tenants.upsert(
      key,
      { displayName: "Synthetic bulk mail SDK", active: true },
      randomUUID(),
    )
  ).resource.id;
  try {
    const issuer = process.env.KURRIER_AUTH_ISSUER;
    assert(issuer);
    const people = [];
    for (const name of ["alice", "bob"]) {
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
    const alice = people[0],
      bob = people[1];
    assert(alice && bob);
    const account = (
      await engine.management.accounts.upsert(
        tenant,
        "shared",
        { displayName: "Shared messages", active: true },
        randomUUID(),
      )
    ).resource.id;
    for (const person of [alice, bob])
      await engine.management.access.replace(
        tenant,
        account,
        person.principal,
        { read: true, modify: person === alice, sendAsAddressIds: [] },
        randomUUID(),
      );
    const session = await engine.mail.session(alice.actor),
      peerSession = await engine.mail.session(bob.actor);
    const folders = await engine.mail.getMailboxes(alice.actor, session, account);
    const inbox = folders.list.find((folder) => folder.role === "inbox"),
      trash = folders.list.find((folder) => folder.role === "trash");
    assert(inbox && trash);
    const raws = [
      `From: sender@example.invalid\r\nTo: shared@example.invalid\r\nSubject: Bulk journey\r\nMessage-ID: <root-${key}@example.invalid>\r\n\r\nOriginal body.\r\n`,
      `From: sender@example.invalid\r\nTo: shared@example.invalid\r\nSubject: Re: Bulk journey\r\nMessage-ID: <reply-${key}@example.invalid>\r\nReferences: <root-${key}@example.invalid>\r\nIn-Reply-To: <root-${key}@example.invalid>\r\n\r\nReply body.\r\n`,
      `From: sender@example.invalid\r\nSubject: Disposable\r\nMessage-ID: <spare-${key}@example.invalid>\r\n\r\nDisposable body.\r\n`,
    ];
    const entries: Record<string, { blobId: string; mailboxIds: Record<string, true> }> = {};
    for (const [index, raw] of raws.entries()) {
      const upload = await engine.mail.upload(
        alice.actor,
        session,
        account,
        new TextEncoder().encode(raw),
      );
      entries[String(index)] = { blobId: upload.blobId, mailboxIds: { [inbox.id]: true } };
    }
    const imported = await engine.mail.importMessages(alice.actor, session, account, entries);
    const first = imported.created?.["0"]?.id,
      second = imported.created?.["1"]?.id,
      spare = imported.created?.["2"]?.id;
    assert(first && second && spare);
    const ids = [first, second, spare];
    const initial = await engine.mail.getMessageSummaries(alice.actor, session, account, ids);
    assert.equal(initial.list.length, 3);
    const byId = (list: typeof initial.list) => new Map(list.map((email) => [email.id, email]));
    const original = byId(initial.list);
    assert.equal(original.get(first)?.threadId, original.get(second)?.threadId);
    const missingUpdate = randomUUID(),
      missingDestroy = randomUUID();
    const moved = await engine.mail.setMessages(alice.actor, session, account, {
      ifInState: initial.state,
      update: {
        [first]: { "keywords/$seen": true, "keywords/work~1urgent~0team": true },
        [second]: { "keywords/$seen": true, mailboxIds: { [trash.id]: true } },
        [missingUpdate]: {},
      },
      destroy: [missingDestroy],
    });
    assert.deepEqual(new Set(Object.keys(moved.updated ?? {})), new Set([first, second]));
    assert.equal(moved.notUpdated?.[missingUpdate]?.type, "notFound");
    assert.equal(moved.notDestroyed?.[missingDestroy]?.type, "notFound");
    const shared = await engine.mail.getMessageSummaries(bob.actor, peerSession, account, ids);
    const sharedById = byId(shared.list);
    assert.deepEqual(sharedById.get(first)?.keywords, { $seen: true, "work/urgent~team": true });
    assert.deepEqual(sharedById.get(second)?.keywords, { $seen: true });
    assert.deepEqual(sharedById.get(second)?.mailboxIds, { [trash.id]: true });
    for (const [index, id] of ids.entries()) {
      const email = sharedById.get(id);
      assert(email);
      assert.equal(email.id, original.get(id)?.id);
      assert.equal(email.threadId, original.get(id)?.threadId);
      assert.equal(email.blobId, original.get(id)?.blobId);
      const bytes = await engine.mail.download(bob.actor, peerSession, account, email.blobId);
      const raw = raws[index];
      assert(raw);
      assert.deepEqual(Buffer.from(await bytes.arrayBuffer()), Buffer.from(raw));
    }
    const beforeRejected = await engine.mail.getMessageSummaries(
      bob.actor,
      peerSession,
      account,
      ids,
    );
    for (const [actor, actorSession, state, expected] of [
      [alice.actor, session, initial.state, "stateMismatch"],
      [bob.actor, peerSession, shared.state, "forbidden"],
    ] as const)
      await assert.rejects(
        engine.mail.setMessages(actor, actorSession, account, {
          ifInState: state,
          destroy: [spare],
        }),
        (error) => error instanceof EngineError && error.code === expected,
      );
    assert.deepEqual(
      await engine.mail.getMessageSummaries(bob.actor, peerSession, account, ids),
      beforeRejected,
    );
    const changed = await engine.mail.setMessages(alice.actor, session, account, {
      ifInState: shared.state,
      update: {
        [first]: { keywords: {} },
        [second]: { [`mailboxIds/${trash.id}`]: null, [`mailboxIds/${inbox.id}`]: true },
      },
      destroy: [spare, missingDestroy],
    });
    assert.deepEqual(changed.destroyed, [spare]);
    assert.equal(changed.notDestroyed?.[missingDestroy]?.type, "notFound");
    const delta = await engine.mail.messageChanges(bob.actor, peerSession, account, shared.state);
    assert.deepEqual(new Set(delta.updated), new Set([first, second]));
    assert.deepEqual(delta.destroyed, [spare]);
    const final = await engine.mail.getMessageSummaries(bob.actor, peerSession, account, ids);
    assert.deepEqual(final.notFound, [spare]);
    assert.deepEqual(byId(final.list).get(first)?.keywords, {});
    assert.deepEqual(byId(final.list).get(second)?.mailboxIds, { [inbox.id]: true });
    await engine.management.access.replace(
      tenant,
      account,
      alice.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const peerBeforeRevokedCall = await engine.mail.getMessageSummaries(
      bob.actor,
      peerSession,
      account,
      ids,
    );
    await assert.rejects(
      engine.mail.setMessages(alice.actor, session, account, {
        ifInState: final.state,
        destroy: [first],
      }),
      (error) =>
        error instanceof EngineError && ["forbidden", "accountNotFound"].includes(error.code),
    );
    assert.deepEqual(
      await engine.mail.getMessageSummaries(bob.actor, peerSession, account, ids),
      peerBeforeRevokedCall,
    );
  } finally {
    await engine.management.tenants.upsert(
      key,
      { displayName: "Synthetic bulk mail SDK", active: false },
      randomUUID(),
    );
  }
});
