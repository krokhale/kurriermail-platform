import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { type CopyInput, EngineError } from "@kurrier/engine";
import { engineClient } from "../lib/helpers/engine/client";

// Canonical import/copy only. No submission, provider event or existing grant is changed.
test("real SDK copy preserves S3 bytes, replay and independent cleanup outcomes", async () => {
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname,
    "/kurriermail_product_test",
  );
  const engine = await engineClient(),
    suffix = randomUUID();
  const tenant = (
    await engine.management.tenants.upsert(
      suffix,
      { displayName: "Synthetic copy integration", active: true },
      randomUUID(),
    )
  ).resource.id;
  try {
    const issuer = process.env.KURRIER_AUTH_ISSUER;
    assert(issuer);
    const subject = `copy-${suffix}`;
    const principal = (
      await engine.management.principals.upsert(
        subject,
        { authIssuer: issuer, authSubject: subject, active: true },
        randomUUID(),
      )
    ).resource.id;
    await engine.management.members.set(tenant, principal, true, randomUUID());
    const actor = { tenantId: tenant, authIssuer: issuer, authSubject: subject };
    const accounts = await Promise.all(
      ["source", "target"].map(
        async (name) =>
          (
            await engine.management.accounts.upsert(
              tenant,
              name,
              { displayName: name, active: true },
              randomUUID(),
            )
          ).resource.id,
      ),
    );
    const source = accounts[0],
      target = accounts[1];
    assert(source && target);
    const access = (account: string, read: boolean, modify: boolean) =>
      engine.management.access.replace(
        tenant,
        account,
        principal,
        { read, modify, sendAsAddressIds: [] },
        randomUUID(),
      );
    await Promise.all([access(source, true, true), access(target, true, true)]);
    const session = await engine.mail.session(actor);
    assert.equal(
      (
        session.capabilities["urn:kurriermail:params:jmap:mail-preview"] as
          | { features?: { crossAccountCopy?: boolean } }
          | undefined
      )?.features?.crossAccountCopy,
      true,
    );
    const inbox = async (account: string) => {
      const folder = (await engine.mail.getMailboxes(actor, session, account)).list.find(
        (item) => item.role === "inbox",
      );
      assert(folder);
      return folder.id;
    };
    const sourceFolder = await inbox(source),
      targetFolder = await inbox(target);
    const raw = Buffer.from(
      [
        "From: Synthetic <sender@example.invalid>",
        "To: Synthetic <reader@example.invalid>",
        "Subject: Synthetic metadata copy",
        `Message-ID: <${suffix}@copy.example.invalid>`,
        'Content-Type: multipart/mixed; boundary="copy"',
        "",
        "--copy",
        "Content-Type: text/plain",
        "",
        "Exact body.",
        "--copy",
        "Content-Type: application/octet-stream",
        'Content-Disposition: attachment; filename="copy.bin"',
        "Content-Transfer-Encoding: base64",
        "",
        "AAEC/w==",
        "--copy--",
        "",
      ].join("\r\n"),
    );
    const malformed = Buffer.from(
      "Subject: Synthetic malformed copy\r\nContent-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG",
    );
    const seed = async (bytes: Buffer) => {
      const uploaded = await engine.mail.upload(actor, session, source, bytes);
      const imported = await engine.mail.importMessages(actor, session, source, {
        seed: {
          blobId: uploaded.blobId,
          mailboxIds: { [sourceFolder]: true },
          keywords: { $flagged: true },
        },
      });
      const item = imported.created?.seed;
      assert(item);
      return item;
    };
    const original = await seed(raw),
      broken = await seed(malformed);
    const summary = async (account: string, ids: string[]) =>
      engine.mail.getMessageSummaries(actor, session, account, ids);
    const bytes = async (account: string, blobId: string) =>
      Buffer.from(
        await (await engine.mail.download(actor, session, account, blobId)).arrayBuffer(),
      );
    const count = async () =>
      (
        await engine.mail.queryMessages(actor, session, target, {
          calculateTotal: true,
        })
      ).total;
    const copy: CopyInput = {
      fromAccountId: source,
      accountId: target,
      mutationId: randomUUID(),
      create: {
        first: { id: original.id, mailboxIds: { [targetFolder]: true } },
        second: {
          id: original.id,
          mailboxIds: { [targetFolder]: true },
          keywords: {},
          receivedAt: "2026-12-18T12:00:00.123456Z",
        },
        missing: { id: randomUUID(), mailboxIds: { [targetFolder]: true } },
        badFolder: { id: original.id, mailboxIds: { [randomUUID()]: true } },
      },
    };
    const result = await engine.mail.copyMessages(actor, session, copy);
    assert.equal(result.cleanup, null);
    const first = result.copy.created?.first,
      second = result.copy.created?.second;
    assert(first && second);
    assert.notEqual(first.id, original.id);
    assert.notEqual(first.id, second.id);
    assert.notEqual(first.blobId, original.blobId);
    assert.notEqual(first.threadId, original.threadId);
    assert.equal(first.threadId, second.threadId);
    assert.equal(result.copy.notCreated?.missing?.type, "notFound");
    assert.equal(result.copy.notCreated?.badFolder?.type, "invalidProperties");
    assert.equal(await count(), 2);
    assert.deepEqual(await engine.mail.copyMessages(actor, session, copy), result);
    assert.equal(await count(), 2);
    await assert.rejects(
      engine.mail.copyMessages(actor, session, { ...copy, ifInState: "different-intent" }),
      (error) => error instanceof EngineError && error.code === "idempotencyConflict",
    );
    assert.equal(await count(), 2);
    assert.deepEqual(await bytes(target, first.blobId), raw);
    const copied = await summary(target, [first.id, second.id]);
    assert.equal(copied.list.find((item) => item.id === first.id)?.keywords.$flagged, true);
    assert.deepEqual(copied.list.find((item) => item.id === second.id)?.keywords, {});
    assert.equal(
      copied.list.find((item) => item.id === second.id)?.receivedAt,
      "2026-12-18T12:00:00.123456Z",
    );
    const originalPart = (
      await engine.mail.getMessageStructure(actor, session, source, original.id)
    ).list[0]?.bodyStructure.subParts?.[1];
    const copiedPart = (await engine.mail.getMessageStructure(actor, session, target, first.id))
      .list[0]?.bodyStructure.subParts?.[1];
    assert(originalPart?.blobId && copiedPart?.blobId);
    assert.notEqual(originalPart.blobId, copiedPart.blobId);
    assert.deepEqual(
      Buffer.from(
        await (
          await engine.mail.downloadPart(actor, session, target, copiedPart.blobId, {
            name: "copy.bin",
            type: "application/octet-stream",
          })
        ).arrayBuffer(),
      ),
      Buffer.from([0, 1, 2, 255]),
    );

    await access(source, true, false);
    const deniedMove: CopyInput = {
      fromAccountId: source,
      accountId: target,
      mutationId: randomUUID(),
      create: { retained: { id: original.id, mailboxIds: { [targetFolder]: true } } },
      onSuccessDestroyOriginal: true,
      destroyFromIfInState: (await summary(source, [])).state,
    };
    const denial = await engine.mail.copyMessages(actor, session, deniedMove);
    assert(denial.copy.created?.retained);
    assert.deepEqual(denial.cleanup, { method: "error", error: { type: "forbidden" } });
    assert.equal((await summary(source, [original.id])).list.length, 1);
    await access(source, true, true);
    assert.deepEqual(await engine.mail.copyMessages(actor, session, deniedMove), denial);
    assert.equal((await summary(source, [original.id])).list.length, 1);

    const staleState = (await summary(source, [])).state;
    await engine.mail.updateMessage(
      actor,
      session,
      source,
      original.id,
      { "keywords/$seen": true },
      staleState,
    );
    const stale = await engine.mail.copyMessages(actor, session, {
      ...deniedMove,
      mutationId: randomUUID(),
      destroyFromIfInState: staleState,
    });
    assert(stale.copy.created?.retained);
    assert.deepEqual(stale.cleanup, { method: "error", error: { type: "stateMismatch" } });
    assert.equal((await summary(source, [original.id])).list.length, 1);

    const move: CopyInput = {
      fromAccountId: source,
      accountId: target,
      mutationId: randomUUID(),
      create: { broken: { id: broken.id, mailboxIds: { [targetFolder]: true } } },
      onSuccessDestroyOriginal: true,
      destroyFromIfInState: (await summary(source, [])).state,
    };
    const moved = await engine.mail.copyMessages(actor, session, move);
    const destination = moved.copy.created?.broken;
    assert(destination);
    assert.equal(moved.cleanup?.method, "Email/set");
    if (moved.cleanup?.method === "Email/set")
      assert.deepEqual(moved.cleanup.result.destroyed, [broken.id]);
    assert.equal((await summary(source, [broken.id])).list.length, 0);
    assert.deepEqual(await bytes(target, destination.blobId), malformed);
    assert.deepEqual(await engine.mail.copyMessages(actor, session, move), moved);
    await assert.rejects(
      engine.mail.getMessages(actor, session, target, [destination.id]),
      (error) => error instanceof EngineError && error.code === "invalidData",
    );
    await access(target, false, false);
    await assert.rejects(
      engine.mail.copyMessages(actor, session, move),
      (error) =>
        error instanceof EngineError && ["forbidden", "accountNotFound"].includes(error.code),
    );
    await access(target, true, true);
    assert.deepEqual(await engine.mail.copyMessages(actor, session, move), moved);
    assert.equal(await count(), 5);
    const noOp = await engine.mail.copyMessages(actor, session, {
      ...move,
      mutationId: randomUUID(),
      create: { absent: { id: randomUUID(), mailboxIds: { [targetFolder]: true } } },
    });
    assert.equal(noOp.cleanup, null);
    assert.equal(noOp.copy.notCreated?.absent?.type, "notFound");
    assert.equal(await count(), 5);
  } finally {
    await engine.management.tenants.upsert(
      suffix,
      { displayName: "Synthetic copy integration", active: false },
      randomUUID(),
    );
  }
});
