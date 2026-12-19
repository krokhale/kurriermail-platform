import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError, JMAP_PREVIEW, type Json, type MailChanges } from "@kurrier/engine";
import { z } from "zod";
import { engineClient } from "../lib/helpers/engine/client";

const digest = (bytes: Buffer) => createHash("sha256").update(bytes).digest("hex");
const errorCode = (code: string) => (error: unknown) =>
  error instanceof EngineError && error.code === code && !error.retryable;
const sameIds = (actual: string[], expected: string[]) =>
  assert.deepEqual(new Set(actual), new Set(expected));

// Do not execute before the independently reviewed changes runtime handoff.
// All writes prepare a fresh synthetic tenant; this test never submits mail.
test("real mail changes reconcile checkpoints, cancellation, source states and current access", async () => {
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
      { displayName: "Synthetic mail changes SDK", active: true },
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
    for (const name of ["source", "target"])
      accounts.push(
        (
          await engine.management.accounts.upsert(
            tenant,
            name,
            { displayName: `Changes ${name}`, active: true },
            randomUUID(),
          )
        ).resource.id,
      );
    const source = accounts[0],
      target = accounts[1];
    assert(source && target);
    for (const account of accounts) {
      await engine.management.access.replace(
        tenant,
        account,
        owner.principal,
        { read: true, modify: true, sendAsAddressIds: [] },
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
    const session = await engine.mail.session(owner.actor);
    // No folders, uploads or messages are prepared until discovery proves handoff.
    z.object({
      features: z.object({ durableChanges: z.literal(true), events: z.literal(true) }),
      maxChangesIds: z.literal(1000),
      maxChangesJournalRows: z.literal(10000),
    }).parse(session.capabilities[JMAP_PREVIEW]);
    const viewerSession = await engine.mail.session(viewer.actor);
    const initial = await engine.mail.getMailboxes(owner.actor, session, source);
    const other = await engine.mail.getMailboxes(owner.actor, session, target);
    const inbox = initial.list.find((row) => row.role === "inbox"),
      archive = initial.list.find((row) => row.role === "archive"),
      targetInbox = other.list.find((row) => row.role === "inbox");
    assert(inbox && archive && targetInbox);
    const emptyEmail = await engine.mail.getMessageSummaries(owner.actor, session, source, []);
    const emptyThread = await engine.mail.getThreads(owner.actor, session, source, []);
    const rawError = async (
      kind: "Email" | "Mailbox" | "Thread",
      args: Record<string, Json>,
      expected: string,
    ) => {
      const result = await engine.mail.call(owner.actor, session, [
        [`${kind}/changes`, args, "delta"],
      ]);
      assert.equal(result.methodResponses.length, 1);
      assert.deepEqual(result.methodResponses[0]?.slice(0, 1), ["error"]);
      assert.equal(result.methodResponses[0]?.[1].type, expected);
    };
    const changes = {
      Email: engine.mail.messageChanges,
      Mailbox: engine.mail.mailboxChanges,
      Thread: engine.mail.threadChanges,
    };
    const initialStates = {
      Email: emptyEmail.state,
      Mailbox: initial.state,
      Thread: emptyThread.state,
    };
    for (const kind of ["Email", "Mailbox", "Thread"] as const) {
      const delta = await changes[kind](owner.actor, session, source, initialStates[kind]);
      assert.equal(delta.oldState, initialStates[kind]);
      assert.equal(delta.newState, initialStates[kind]);
      assert.equal(delta.hasMoreChanges, false);
      assert.deepEqual([delta.created, delta.updated, delta.destroyed], [[], [], []]);
      await rawError(
        kind,
        { accountId: source, sinceState: initialStates[kind], maxChanges: 0 },
        "invalidArguments",
      );
      await rawError(
        kind,
        { accountId: source, sinceState: initialStates[kind], unknown: null },
        "invalidArguments",
      );
      await rawError(
        kind,
        { accountId: source, sinceState: "bounded-unknown" },
        "cannotCalculateChanges",
      );
    }
    const made = await engine.mail.setMailboxes(owner.actor, session, source, {
      ifInState: initial.state,
      create: { a: { name: "Changes A" }, b: { name: "Changes B" } },
    });
    const a = made.created?.a?.id,
      b = made.created?.b?.id;
    assert(a && b);
    const renamed = await engine.mail.setMailboxes(owner.actor, session, source, {
      ifInState: made.newState,
      update: { [a]: { name: "Changes A renamed" } },
    });
    const removed = await engine.mail.setMailboxes(owner.actor, session, source, {
      ifInState: renamed.newState,
      destroy: [b],
    });
    assert.deepEqual(removed.destroyed, [b]);
    const later = await engine.mail.setMailboxes(owner.actor, session, source, {
      ifInState: removed.newState,
      create: { c: { name: "Changes C" } },
    });
    const c = later.created?.c?.id;
    assert(c);
    // Two distinct touched IDs exhaust this prefix even though B cancels out.
    const first = await engine.mail.mailboxChanges(owner.actor, session, source, initial.state, 2);
    sameIds(first.created, [a]);
    assert.deepEqual([first.updated, first.destroyed], [[], []]);
    assert(first.hasMoreChanges && first.newState !== initial.state);
    assert.equal(first.updatedProperties, null);
    const second = await engine.mail.mailboxChanges(
      owner.actor,
      session,
      source,
      first.newState,
      2,
    );
    sameIds(second.created, [c]);
    assert.equal(second.hasMoreChanges, false);
    assert.equal(second.newState, later.newState);
    assert.equal(second.oldState, first.newState);
    const mailboxCursor = later.newState;
    const ephemeral = await engine.mail.setMailboxes(owner.actor, session, source, {
      ifInState: mailboxCursor,
      create: { d: { name: "Changes ephemeral" } },
    });
    const d = ephemeral.created?.d?.id;
    assert(d);
    const noLonger = await engine.mail.setMailboxes(owner.actor, session, source, {
      ifInState: ephemeral.newState,
      destroy: [d],
    });
    const next = await engine.mail.setMailboxes(owner.actor, session, source, {
      ifInState: noLonger.newState,
      create: { e: { name: "Changes after empty" } },
    });
    const e = next.created?.e?.id;
    assert(e);
    const cancelled = await engine.mail.mailboxChanges(
      owner.actor,
      session,
      source,
      mailboxCursor,
      1,
    );
    assert.deepEqual([cancelled.created, cancelled.updated, cancelled.destroyed], [[], [], []]);
    assert(cancelled.hasMoreChanges && cancelled.newState !== mailboxCursor);
    const afterEmpty = await engine.mail.mailboxChanges(
      owner.actor,
      session,
      source,
      cancelled.newState,
      1,
    );
    sameIds(afterEmpty.created, [e]);
    assert.equal(afterEmpty.newState, next.newState);
    assert.equal(afterEmpty.hasMoreChanges, false);

    const original = Buffer.from(
      `From: source@example.invalid\r\nSubject: Changes ${key}\r\nMessage-ID: <changes-root-${key}@example.invalid>\r\n\r\nCanonical changes bytes.\r\n`,
    );
    const uploaded = await engine.mail.upload(owner.actor, session, source, original);
    const imported = await engine.mail.importMessages(owner.actor, session, source, {
      root: { blobId: uploaded.blobId, mailboxIds: { [inbox.id]: true, [archive.id]: true } },
    });
    const root = imported.created?.root;
    assert(root && imported.oldState);
    // A single Email import updates BOTH folders in one atomic checkpoint.
    await assert.rejects(
      engine.mail.mailboxChanges(owner.actor, session, source, next.newState, 1),
      errorCode("cannotCalculateChanges"),
    );
    const whole = await engine.mail.mailboxChanges(owner.actor, session, source, next.newState, 2);
    sameIds(whole.updated, [inbox.id, archive.id]);
    assert.equal(whole.hasMoreChanges, false);
    sameIds(
      (await engine.mail.messageChanges(owner.actor, session, source, imported.oldState)).created,
      [root.id],
    );
    assert.deepEqual(
      (await engine.mail.messageChanges(owner.actor, session, source, imported.newState)).created,
      [],
    );
    const rootThread = await engine.mail.getThreads(owner.actor, session, source, [root.threadId]);
    sameIds(
      (await engine.mail.threadChanges(owner.actor, session, source, emptyThread.state)).created,
      [root.threadId],
    );
    const updated = await engine.mail.setMessages(owner.actor, session, source, {
      ifInState: imported.newState,
      update: { [root.id]: { "keywords/$seen": true } },
    });
    sameIds(
      (await engine.mail.messageChanges(owner.actor, session, source, imported.newState)).updated,
      [root.id],
    );
    const importChild = async (suffix: string) => {
      const raw = Buffer.from(
        `From: source@example.invalid\r\nSubject: Re: Changes ${key}\r\nMessage-ID: <changes-${suffix}-${key}@example.invalid>\r\nReferences: <changes-root-${key}@example.invalid>\r\n\r\nChild ${suffix}.\r\n`,
      );
      const blob = await engine.mail.upload(owner.actor, session, source, raw);
      return engine.mail.importMessages(owner.actor, session, source, {
        child: { blobId: blob.blobId, mailboxIds: { [inbox.id]: true } },
      });
    };
    const child = await importChild("cancelled"),
      childItem = child.created?.child;
    assert(childItem && childItem.threadId === root.threadId);
    const destroyed = await engine.mail.setMessages(owner.actor, session, source, {
      ifInState: child.newState,
      destroy: [childItem.id],
    });
    assert.deepEqual(destroyed.destroyed, [childItem.id]);
    const living = await importChild("living"),
      livingItem = living.created?.child;
    assert(livingItem && livingItem.threadId === root.threadId);
    const emailEmpty = await engine.mail.messageChanges(
      owner.actor,
      session,
      source,
      updated.newState,
      1,
    );
    assert.deepEqual([emailEmpty.created, emailEmpty.updated, emailEmpty.destroyed], [[], [], []]);
    assert(emailEmpty.hasMoreChanges && emailEmpty.newState !== updated.newState);
    const emailNext = await engine.mail.messageChanges(
      owner.actor,
      session,
      source,
      emailEmpty.newState,
      1,
    );
    sameIds(emailNext.created, [livingItem.id]);
    assert.equal(emailNext.newState, living.newState);
    assert.equal(emailNext.hasMoreChanges, false);
    const threadDelta = await engine.mail.threadChanges(
      owner.actor,
      session,
      source,
      rootThread.state,
      1,
    );
    sameIds(threadDelta.updated, [root.threadId]);
    assert.deepEqual([threadDelta.created, threadDelta.destroyed], [[], []]);
    // Copy returns a target Email checkpoint; source state and bytes remain intact.
    const targetState = await engine.mail.getMessageSummaries(owner.actor, session, target, []);
    const copied = await engine.mail.copyMessages(owner.actor, session, {
      mutationId: randomUUID(),
      fromAccountId: source,
      accountId: target,
      ifFromInState: living.newState,
      ifInState: targetState.state,
      create: { root: { id: root.id, mailboxIds: { [targetInbox.id]: true } } },
    });
    const copiedRoot = copied.copy.created?.root;
    assert(copiedRoot && copied.cleanup === null);
    sameIds(
      (
        await engine.mail.messageChanges(
          owner.actor,
          session,
          target,
          copied.copy.oldState ?? targetState.state,
        )
      ).created,
      [copiedRoot.id],
    );
    assert.equal(
      (await engine.mail.messageChanges(owner.actor, session, target, copied.copy.newState))
        .newState,
      copied.copy.newState,
    );

    const snapshot = async () => ({
      folders: await engine.mail.getMailboxes(owner.actor, session, source),
      emails: await engine.mail.getMessageSummaries(owner.actor, session, source, [
        root.id,
        livingItem.id,
      ]),
      threads: await engine.mail.getThreads(owner.actor, session, source, [root.threadId]),
      target: await engine.mail.getMessageSummaries(owner.actor, session, target, [copiedRoot.id]),
      rawHash: digest(
        Buffer.from(
          await (
            await engine.mail.download(owner.actor, session, source, root.blobId)
          ).arrayBuffer(),
        ),
      ),
    });
    const before = await snapshot();
    assert.equal(before.rawHash, digest(original));
    const states = {
      Email: before.emails.state,
      Mailbox: before.folders.state,
      Thread: before.threads.state,
    };
    for (const kind of ["Email", "Mailbox", "Thread"] as const) {
      const unchanged = await changes[kind](owner.actor, session, source, states[kind]);
      assert.equal(unchanged.newState, states[kind]);
      assert.equal(unchanged.hasMoreChanges, false);
      assert.deepEqual([unchanged.created, unchanged.updated, unchanged.destroyed], [[], [], []]);
      const peer: MailChanges = await changes[kind](
        viewer.actor,
        viewerSession,
        source,
        states[kind],
        1,
      );
      assert.equal(peer.newState, states[kind]);
    }
    // Use raw calls for nullable/larger limits, preserving typed numeric subset.
    for (const maxChanges of [null, 9007199254740991]) {
      const raw = await engine.mail.call(owner.actor, session, [
        ["Email/changes", { accountId: source, sinceState: states.Email, maxChanges }, "limit"],
      ]);
      assert.equal(raw.methodResponses[0]?.[0], "Email/changes");
      assert.equal(raw.methodResponses[0]?.[1].newState, states.Email);
    }
    await assert.rejects(
      engine.mail.messageChanges(owner.actor, session, source, copied.copy.newState),
      errorCode("cannotCalculateChanges"),
    );
    await assert.rejects(
      engine.mail.messageChanges(owner.actor, session, source, states.Thread),
      errorCode("cannotCalculateChanges"),
    );
    const controller = new AbortController(),
      timer = setTimeout(() => controller.abort(), 10000);
    const events = engine.mail.subscribe(owner.actor, session, controller.signal);
    try {
      const event = await events.next();
      assert(!event.done);
      const current = event.value.changed[source];
      assert(current?.Email && current.Mailbox && current.Thread);
      for (const kind of ["Email", "Mailbox", "Thread"] as const) {
        const cursor = current[kind];
        assert(cursor);
        assert.equal((await changes[kind](owner.actor, session, source, cursor)).newState, cursor);
      }
    } finally {
      clearTimeout(timer);
      controller.abort();
      await events.return();
    }
    assert.deepEqual(await snapshot(), before);
    await engine.management.access.replace(
      tenant,
      source,
      viewer.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const afterAcl = await snapshot();
    for (const kind of ["Email", "Mailbox", "Thread"] as const)
      for (const cursor of [states[kind], "bounded-unknown"])
        await assert.rejects(
          changes[kind](viewer.actor, viewerSession, source, cursor, 1),
          errorCode("accountNotFound"),
        );
    assert.deepEqual(await snapshot(), afterAcl);
    // Previously issued cursors remain usable after restoring this synthetic viewer.
    await engine.management.access.replace(
      tenant,
      source,
      viewer.principal,
      { read: true, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const restored = await snapshot();
    for (const kind of ["Email", "Mailbox", "Thread"] as const)
      assert.equal(
        (await changes[kind](viewer.actor, viewerSession, source, states[kind])).newState,
        restored[kind === "Email" ? "emails" : kind === "Mailbox" ? "folders" : "threads"].state,
      );
  } finally {
    await engine.management.tenants.upsert(
      key,
      { displayName: "Synthetic mail changes SDK", active: false },
      randomUUID(),
    );
  }
});
