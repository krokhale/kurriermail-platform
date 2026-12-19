import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError } from "@kurrier/engine";
import { engineClient } from "../lib/helpers/engine/client";

// New synthetic shared account only; never submits mail or changes existing grants.
test("real SDK mailbox writes preserve hierarchy, guarded partial outcomes and current permissions", async () => {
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
      { displayName: "Synthetic mailbox SDK", active: true },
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
        { displayName: "Shared folders", active: true },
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
    const folders = () => engine.mail.getMailboxes(alice.actor, session, account);
    const initial = await folders();
    const inbox = initial.list.find((folder) => folder.role === "inbox");
    assert(inbox);
    const created = await engine.mail.setMailboxes(alice.actor, session, account, {
      ifInState: initial.state,
      create: {
        child: { name: "Receipts", parentId: "#parent" },
        parent: { name: "  Café  ", parentId: null },
        bad: { name: "Missing parent", parentId: "#missing" },
      },
    });
    const parent = created.created?.parent?.id,
      child = created.created?.child?.id;
    assert(parent && child);
    assert.equal(created.notCreated?.bad?.type, "invalidProperties");
    const afterCreate = await folders();
    assert.equal(afterCreate.list.find((folder) => folder.id === parent)?.name, "  Café  ");
    assert.equal(afterCreate.list.find((folder) => folder.id === child)?.parentId, parent);
    const changes = await engine.mail.mailboxChanges(alice.actor, session, account, initial.state);
    assert.deepEqual(new Set(changes.created), new Set([parent, child]));
    await assert.rejects(
      engine.mail.setMailboxes(alice.actor, session, account, {
        ifInState: initial.state,
        create: { stale: { name: "Do not repeat" } },
      }),
      (error) => error instanceof EngineError && error.code === "stateMismatch",
    );
    assert.deepEqual(await folders(), afterCreate);
    const partial = await engine.mail.setMailboxes(alice.actor, session, account, {
      ifInState: afterCreate.state,
      create: { duplicate: { name: "  Café  " }, archive: { name: "Archive" } },
    });
    const archive = partial.created?.archive?.id;
    assert(archive);
    assert.equal(partial.notCreated?.duplicate?.type, "alreadyExists");
    const raw = Buffer.from(
      "Subject: Folder membership stays logical\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nExact synthetic café bytes.",
    );
    const upload = await engine.mail.upload(alice.actor, session, account, raw);
    const imported = await engine.mail.importMessages(alice.actor, session, account, {
      item: { blobId: upload.blobId, mailboxIds: { [child]: true } },
    });
    const email = imported.created?.item;
    assert(email);
    const protectedDeletes = await engine.mail.setMailboxes(alice.actor, session, account, {
      ifInState: (await folders()).state,
      destroy: [parent, child, inbox.id],
    });
    assert.equal(protectedDeletes.notDestroyed?.[parent]?.type, "mailboxHasChild");
    assert.equal(protectedDeletes.notDestroyed?.[child]?.type, "mailboxHasEmail");
    assert.equal(protectedDeletes.notDestroyed?.[inbox.id]?.type, "forbidden");
    const beforeRename = await engine.mail.getMessageSummaries(alice.actor, session, account, [
      email.id,
    ]);
    const renamed = await engine.mail.setMailboxes(alice.actor, session, account, {
      ifInState: (await folders()).state,
      update: { [parent]: { name: "Renamed" }, [child]: { parentId: archive } },
    });
    assert.deepEqual(new Set(Object.keys(renamed.updated ?? {})), new Set([parent, child]));
    assert.deepEqual(
      await engine.mail.getMessageSummaries(alice.actor, session, account, [email.id]),
      beforeRename,
    );
    const bytes = async () =>
      Buffer.from(
        await (
          await engine.mail.download(alice.actor, session, account, email.blobId)
        ).arrayBuffer(),
      );
    assert.deepEqual(await bytes(), raw);
    await engine.mail.updateMessage(
      alice.actor,
      session,
      account,
      email.id,
      {
        mailboxIds: { [archive]: true },
      },
      beforeRename.state,
    );
    const moved = await engine.mail.getMessageSummaries(alice.actor, session, account, [email.id]);
    assert.equal(moved.list[0]?.id, email.id);
    assert.deepEqual(moved.list[0]?.mailboxIds, { [archive]: true });
    assert.deepEqual(await bytes(), raw);
    const removed = await engine.mail.setMailboxes(alice.actor, session, account, {
      ifInState: (await folders()).state,
      destroy: [child, parent],
    });
    assert.deepEqual(removed.destroyed, [child, parent]);
    const beforeDenial = await folders();
    await assert.rejects(
      engine.mail.setMailboxes(bob.actor, peerSession, account, {
        ifInState: beforeDenial.state,
        create: { denied: { name: "Read only" } },
      }),
      (error) =>
        error instanceof EngineError && ["forbidden", "accountReadOnly"].includes(error.code),
    );
    assert.deepEqual(await folders(), beforeDenial);
    await engine.management.access.replace(
      tenant,
      account,
      alice.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const peerBeforeRevokedAttempt = await engine.mail.getMailboxes(
      bob.actor,
      peerSession,
      account,
    );
    await assert.rejects(
      engine.mail.setMailboxes(alice.actor, session, account, {
        ifInState: peerBeforeRevokedAttempt.state,
        update: { [archive]: { name: "Revoked" } },
      }),
      (error) =>
        error instanceof EngineError && ["forbidden", "accountNotFound"].includes(error.code),
    );
    const peer = await engine.mail.getMailboxes(bob.actor, peerSession, account);
    assert.deepEqual(peer, peerBeforeRevokedAttempt);
    assert.equal(peer.list.find((folder) => folder.id === archive)?.name, "Archive");
  } finally {
    await engine.management.tenants.upsert(
      key,
      { displayName: "Synthetic mailbox SDK", active: false },
      randomUUID(),
    );
  }
});
