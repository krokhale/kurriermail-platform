import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError } from "@kurrier/engine";
import { engineClient } from "../lib/helpers/engine/client";
import { readSelectedEmail } from "../lib/helpers/mail/data";

// Isolated canonical import/read only: this journey never submits a message.
test("real SDK MIME reads preserve bytes, decoded parts and current shared access", async () => {
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname,
    "/kurriermail_product_test",
  );
  const engine = await engineClient(),
    suffix = randomUUID();
  const tenant = (
    await engine.management.tenants.upsert(
      suffix,
      { displayName: "Synthetic MIME integration", active: true },
      randomUUID(),
    )
  ).resource.id;
  const issuer = process.env.KURRIER_AUTH_ISSUER;
  assert(issuer);
  const people = await Promise.all(
    ["alice", "bob"].map(async (name) => {
      const subject = `${name}-${suffix}`;
      const principal = (
        await engine.management.principals.upsert(
          subject,
          { authIssuer: issuer, authSubject: subject, active: true },
          randomUUID(),
        )
      ).resource.id;
      await engine.management.members.set(tenant, principal, true, randomUUID());
      return { principal, actor: { tenantId: tenant, authIssuer: issuer, authSubject: subject } };
    }),
  );
  const alice = people[0],
    bob = people[1];
  assert(alice && bob);
  try {
    const account = (
      await engine.management.accounts.upsert(
        tenant,
        "mail",
        { displayName: "MIME mail", active: true },
        randomUUID(),
      )
    ).resource.id;
    const other = (
      await engine.management.accounts.upsert(
        tenant,
        "other",
        { displayName: "Other mail", active: true },
        randomUUID(),
      )
    ).resource.id;
    for (const id of [account, other])
      await engine.management.access.replace(
        tenant,
        id,
        alice.principal,
        { read: true, modify: true, sendAsAddressIds: [] },
        randomUUID(),
      );
    const session = await engine.mail.session(alice.actor);
    const inbox = (await engine.mail.getMailboxes(alice.actor, session, account)).list.find(
      (f) => f.role === "inbox",
    );
    assert(inbox);
    const embedded = Buffer.from(
      "From: Embedded <embedded@example.invalid>\r\nSubject: Attached message · café\r\nContent-Type: text/plain\r\n\r\nInner bytes.\r\n",
    );
    const binary = Buffer.from([0, 1, 2, 255]);
    const raw = Buffer.from(
      [
        "From: Synthetic <sender@example.invalid>",
        "To: reader@example.invalid",
        "Subject: SDK MIME structure",
        `Message-ID: <${suffix}@mime.example.invalid>`,
        "MIME-Version: 1.0",
        "X-Order: first",
        "X-Order: second",
        'Content-Type: multipart/mixed; boundary="outer"',
        "",
        "--outer",
        "Content-Type: text/plain; charset=utf-8",
        "Content-Transfer-Encoding: quoted-printable",
        "",
        "Synthetic caf=C3=A9 body.",
        "Second line.",
        "--outer",
        "Content-Type: application/octet-stream",
        "Content-Transfer-Encoding: base64",
        "Content-Disposition: attachment; filename*=utf-8''notes%20caf%C3%A9.bin",
        "Content-ID: <binary@example.invalid>",
        "Content-Language: en, fr",
        "Content-Location: https://never-fetch.example.invalid/binary",
        "",
        binary.toString("base64"),
        "--outer",
        "Content-Type: message/global",
        "Content-Transfer-Encoding: base64",
        'Content-Disposition: attachment; filename="attached.eml"',
        "",
        embedded.toString("base64"),
        "--outer",
        "Content-Type: application/octet-stream",
        'Content-Disposition: attachment; filename="empty.bin"',
        "",
        "",
        "--outer--",
        "",
      ].join("\r\n"),
    );
    const upload = await engine.mail.upload(alice.actor, session, account, raw);
    const imported = await engine.mail.importMessages(alice.actor, session, account, {
      first: { blobId: upload.blobId, mailboxIds: { [inbox.id]: true } },
      second: { blobId: upload.blobId, mailboxIds: { [inbox.id]: true } },
    });
    const first = imported.created?.first,
      second = imported.created?.second;
    assert(first && second);
    assert.notEqual(first.id, second.id);
    const summary = await engine.mail.getMessageSummaries(alice.actor, session, account, [
      first.id,
    ]);
    assert.equal(summary.list[0]?.hasAttachment, true);
    assert.equal(Object.hasOwn(summary.list[0] ?? {}, "attachments"), false);
    const selected = await engine.mail.getMessages(alice.actor, session, account, [first.id], {
      fetchTextBodyValues: true,
    });
    assert.equal(selected.list[0]?.bodyValues["1.1"]?.value, "Synthetic café body.\nSecond line.");
    const broken = Buffer.from(
      "Subject: Synthetic unreadable body\r\nContent-Type: text/plain\r\nContent-Transfer-Encoding: base64\r\n\r\n!!!",
    );
    const brokenUpload = await engine.mail.upload(alice.actor, session, account, broken);
    const brokenResult = await engine.mail.importMessages(alice.actor, session, account, {
      broken: { blobId: brokenUpload.blobId, mailboxIds: { [inbox.id]: true } },
    });
    const brokenEmail = brokenResult.created?.broken;
    assert(brokenEmail);
    const fallback = await readSelectedEmail(engine, alice.actor, session, account, brokenEmail.id);
    assert.equal(fallback.selected?.subject, "Synthetic unreadable body");
    assert.equal(fallback.content, null);
    assert.equal(fallback.bodyUnavailable, true);
    assert.deepEqual(
      Buffer.from(
        await (
          await engine.mail.download(alice.actor, session, account, brokenEmail.blobId)
        ).arrayBuffer(),
      ),
      broken,
    );
    const structure = (
      await engine.mail.getMessageStructure(alice.actor, session, account, first.id, true)
    ).list[0]?.bodyStructure;
    assert(structure);
    assert.equal(structure.type, "multipart/mixed");
    assert.equal(structure.blobId, null);
    assert.deepEqual(
      structure.headers
        ?.filter((h) => h.name.toLowerCase() === "x-order")
        .map((h) => h.value.trim()),
      ["first", "second"],
    );
    const parts = structure.subParts;
    assert(parts && parts.length === 4);
    const attachment = parts[1],
      message = parts[2],
      empty = parts[3];
    assert(attachment && message && empty);
    assert.equal(attachment.name, "notes café.bin");
    assert.equal(attachment.cid, "binary@example.invalid");
    assert.deepEqual(attachment.language, ["en", "fr"]);
    assert.equal(attachment.location, "https://never-fetch.example.invalid/binary");
    assert.equal(attachment.size, 4);
    assert(attachment.blobId);
    assert.equal(message.subParts, null);
    assert(message.blobId && empty.blobId);
    assert.equal(empty.size, 0);
    const plain = parts[0];
    assert(plain?.blobId);
    const plainDownload = await engine.mail.downloadPart(
      alice.actor,
      session,
      account,
      plain.blobId,
      { name: "body.txt", type: "text/plain" },
    );
    assert.deepEqual(
      Buffer.from(await plainDownload.arrayBuffer()),
      Buffer.from("Synthetic café body.\r\nSecond line."),
    );
    const download = (
      who: typeof alice,
      blobId: string,
      name: string,
      type: string,
      accountId = account,
    ) => engine.mail.downloadPart(who.actor, session, accountId, blobId, { name, type });
    const response = await download(
      alice,
      attachment.blobId,
      attachment.name ?? "attachment",
      attachment.type,
    );
    assert.equal(response.headers.get("cache-control"), "no-store");
    assert.equal(response.headers.get("x-content-type-options"), "nosniff");
    assert(response.headers.get("content-disposition")?.includes("filename*=UTF-8''"));
    assert.deepEqual(Buffer.from(await response.arrayBuffer()), binary);
    assert.deepEqual(
      Buffer.from(
        await (await download(alice, message.blobId, "attached.eml", message.type)).arrayBuffer(),
      ),
      embedded,
    );
    assert.equal(
      (await (await download(alice, empty.blobId, "empty.bin", empty.type)).arrayBuffer())
        .byteLength,
      0,
    );
    assert.deepEqual(
      Buffer.from(
        await (
          await engine.mail.download(alice.actor, session, account, first.blobId)
        ).arrayBuffer(),
      ),
      raw,
    );
    await assert.rejects(
      download(alice, attachment.blobId, "notes.bin", attachment.type, other),
      (e) => e instanceof EngineError && ["notFound", "forbidden"].includes(e.code),
    );
    await assert.rejects(
      download(bob, attachment.blobId, "notes.bin", attachment.type),
      (e) => e instanceof EngineError && ["notFound", "forbidden"].includes(e.code),
    );
    await engine.management.access.replace(
      tenant,
      account,
      bob.principal,
      { read: true, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    assert.deepEqual(
      Buffer.from(
        await (await download(bob, attachment.blobId, "notes.bin", attachment.type)).arrayBuffer(),
      ),
      binary,
    );
    await engine.management.access.replace(
      tenant,
      account,
      bob.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    await assert.rejects(
      download(bob, attachment.blobId, "notes.bin", attachment.type),
      (e) => e instanceof EngineError && ["notFound", "forbidden"].includes(e.code),
    );
    assert.deepEqual(
      Buffer.from(
        await (
          await download(alice, attachment.blobId, "notes.bin", attachment.type)
        ).arrayBuffer(),
      ),
      binary,
    );
    const state = (await engine.mail.getMessageSummaries(alice.actor, session, account, [])).state;
    const deletion = await engine.mail.call(alice.actor, session, [
      ["Email/set", { accountId: account, ifInState: state, destroy: [first.id] }, "delete"],
    ]);
    assert.equal(deletion.methodResponses[0]?.[0], "Email/set");
    assert.deepEqual(deletion.methodResponses[0]?.[1].destroyed, [first.id]);
    await assert.rejects(
      download(alice, attachment.blobId, "notes.bin", attachment.type),
      (e) => e instanceof EngineError && e.code === "notFound",
    );
    const remaining = (
      await engine.mail.getMessageStructure(alice.actor, session, account, second.id)
    ).list[0];
    assert(remaining);
    assert.notEqual(remaining.bodyStructure.subParts?.[1]?.blobId, attachment.blobId);
  } finally {
    await engine.management.tenants.upsert(
      suffix,
      { displayName: "Synthetic MIME integration", active: false },
      randomUUID(),
    );
  }
});
