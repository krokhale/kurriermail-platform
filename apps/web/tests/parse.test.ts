import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError, type ParsedEmail } from "@kurrier/engine";
import { engineClient } from "../lib/helpers/engine/client";

// Import/read only in a new synthetic tenant. This journey never submits mail.
test("real SDK parsing retains nested bytes, private origins and read-only mailbox state", async () => {
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname,
    "/kurriermail_product_test",
  );
  const engine = await engineClient(),
    suffix = randomUUID();
  const tenant = (
    await engine.management.tenants.upsert(
      suffix,
      { displayName: "Synthetic parsing integration", active: true },
      randomUUID(),
    )
  ).resource.id;
  try {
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
    const accounts = await Promise.all(
      ["messages", "other"].map(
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
    const account = accounts[0],
      other = accounts[1];
    assert(account && other);
    for (const id of accounts)
      await engine.management.access.replace(
        tenant,
        id,
        alice.principal,
        { read: true, modify: true, sendAsAddressIds: [] },
        randomUUID(),
      );
    const session = await engine.mail.session(alice.actor);
    assert.equal(
      (
        session.capabilities["urn:kurriermail:params:jmap:mail-preview"] as
          | { features?: { emailParse?: boolean } }
          | undefined
      )?.features?.emailParse,
      true,
    );
    const inbox = (await engine.mail.getMailboxes(alice.actor, session, account)).list.find(
      (f) => f.role === "inbox",
    );
    assert(inbox);
    const state = async () =>
      (await engine.mail.getMessageSummaries(alice.actor, session, account, [])).state;
    const count = async () =>
      (await engine.mail.queryMessages(alice.actor, session, account, { calculateTotal: true }))
        .total;
    const encode = (bytes: Buffer) =>
      bytes
        .toString("base64")
        .match(/.{1,76}/g)
        ?.join("\r\n") ?? "";
    const binary = Buffer.from([0, 1, 2, 255]);
    const deep = Buffer.from(
      [
        "From: Synthetic <inner@example.invalid>",
        "Subject: Deep café",
        `Message-ID: <deep-${suffix}@example.invalid>`,
        'Content-Type: multipart/mixed; boundary="deep"',
        "MIME-Version: 1.0",
        "",
        "--deep",
        "Content-Type: text/plain; charset=utf-8",
        "Content-Transfer-Encoding: quoted-printable",
        "",
        "Deep caf=C3=A9.",
        "Line two.",
        "--deep",
        "Content-Type: application/octet-stream",
        "Content-Transfer-Encoding: base64",
        "Content-Disposition: attachment; filename*=utf-8''pi%C3%A8ce.bin",
        "",
        binary.toString("base64"),
        "--deep",
        "Content-Type: application/octet-stream",
        'Content-Disposition: attachment; filename="empty.bin"',
        "",
        "",
        "--deep--",
        "",
      ].join("\r\n"),
    );
    const largeText = Array(3000).fill("Synthetic large attached body.").join("\r\n");
    const inner = Buffer.from(
      [
        "From: Álïce <inner@example.invalid>",
        "Subject: Nested café",
        `Message-ID: <inner-${suffix}@example.invalid>`,
        'Content-Type: multipart/mixed; boundary="inner"',
        "MIME-Version: 1.0",
        "",
        "--inner",
        "Content-Type: text/plain; charset=utf-8",
        "",
        largeText,
        "--inner",
        "Content-Type: message/global",
        "Content-Transfer-Encoding: base64",
        'Content-Disposition: attachment; filename="deep.eml"',
        "",
        encode(deep),
        "--inner--",
        "",
      ].join("\r\n"),
    );
    assert(inner.length > 65536);
    const raw = Buffer.from(
      [
        "From: Synthetic <outer@example.invalid>",
        "Subject: Outer message",
        `Message-ID: <outer-${suffix}@example.invalid>`,
        "X-Test: first",
        "X-Test: second",
        'Content-Type: multipart/mixed; boundary="outer"',
        "MIME-Version: 1.0",
        "",
        "--outer",
        "Content-Type: text/plain",
        "",
        "Outer body.",
        "--outer",
        "Content-Type: message/rfc822",
        "Content-Transfer-Encoding: base64",
        'Content-Disposition: attachment; filename="nested.eml"',
        "",
        encode(inner),
        "--outer--",
        "",
      ].join("\r\n"),
    );
    const upload = await engine.mail.upload(
      alice.actor,
      session,
      account,
      raw,
      "application/octet-stream",
    );
    const initial = await state();
    const parseOne = async (blobId: string) => {
      const result = await engine.mail.parseMessages(alice.actor, session, account, [blobId], {
        fetchTextBodyValues: true,
        maxBodyValueBytes: Number.MAX_SAFE_INTEGER,
        includeHeaders: true,
      });
      const message = result.parsed?.[blobId];
      assert(message);
      assert.equal(message.id, null);
      assert.equal(message.threadId, null);
      assert.equal(message.mailboxIds, null);
      assert.equal(message.keywords, null);
      assert.equal(message.receivedAt, null);
      return message;
    };
    const download = async (part: ParsedEmail["attachments"][number]) =>
      Buffer.from(
        await (
          await engine.mail.downloadPart(alice.actor, session, account, part.blobId, {
            name: part.name ?? "part.bin",
            type: part.type,
          })
        ).arrayBuffer(),
      );
    const outerParsed = await parseOne(upload.blobId);
    assert.equal(outerParsed.subject, "Outer message");
    assert.deepEqual(
      outerParsed.headers
        ?.filter((h) => h.name.toLowerCase() === "x-test")
        .map((h) => h.value.trim()),
      ["first", "second"],
    );
    const outerAttachment = outerParsed.attachments[0];
    assert(outerAttachment);
    assert.equal(outerAttachment.type, "message/rfc822");
    assert.equal(outerAttachment.subParts, null);
    assert(outerAttachment.blobId.startsWith("d1_u_"));
    assert.deepEqual(await download(outerAttachment), inner);
    const innerParsed = await parseOne(outerAttachment.blobId);
    assert.equal(innerParsed.subject, "Nested café");
    assert.equal(innerParsed.from?.[0]?.name, "Álïce");
    const value = innerParsed.bodyValues["1.1"];
    assert(value);
    assert.equal(Buffer.byteLength(value.value), 65536);
    assert.equal(value.isTruncated, true);
    const largePart = innerParsed.textBody[0];
    assert(largePart);
    assert.deepEqual(await download(largePart), Buffer.from(largeText));
    const deepAttachment = innerParsed.attachments[0];
    assert(deepAttachment);
    assert.equal(deepAttachment.type, "message/global");
    assert.equal(deepAttachment.subParts, null);
    assert(deepAttachment.blobId.includes("_m_"));
    assert.deepEqual(await download(deepAttachment), deep);
    const deepParsed = await parseOne(deepAttachment.blobId);
    assert.equal(deepParsed.subject, "Deep café");
    assert.equal(deepParsed.bodyValues["1.1"]?.value, "Deep café.\nLine two.");
    const file = deepParsed.attachments.find((p) => p.name === "pièce.bin");
    const empty = deepParsed.attachments.find((p) => p.name === "empty.bin");
    assert(file && empty);
    assert.equal(file.size, 4);
    assert.equal(empty.size, 0);
    assert.deepEqual(await download(file), binary);
    assert.equal((await download(empty)).length, 0);
    const text = deepParsed.textBody[0];
    assert(text);
    assert.deepEqual(await download(text), Buffer.from("Deep café.\r\nLine two."));
    assert.equal(await count(), 0);
    assert.equal(await state(), initial);

    await engine.management.access.replace(
      tenant,
      account,
      bob.principal,
      { read: true, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const bobSession = await engine.mail.session(bob.actor);
    assert.equal(bobSession.accounts[account]?.isReadOnly, true);
    const privateIds = [upload.blobId, outerAttachment.blobId, file.blobId];
    const hidden = await engine.mail.parseMessages(bob.actor, bobSession, account, privateIds);
    assert.equal(hidden.parsed, null);
    assert.deepEqual(hidden.notFound, privateIds);
    await assert.rejects(
      engine.mail.downloadPart(bob.actor, bobSession, account, file.blobId, {
        name: "private.bin",
        type: file.type,
      }),
      (e) => e instanceof EngineError && e.code === "notFound",
    );
    const wrongAccount = await engine.mail.parseMessages(alice.actor, session, other, [
      upload.blobId,
      file.blobId,
    ]);
    assert.deepEqual(wrongAccount.notFound, [upload.blobId, file.blobId]);

    // The large base64 RFC822 attachment must work consistently through import,
    // ordinary structure reads, canonical legacy p_ downloads and explicit parse.
    const imported = await engine.mail.importMessages(alice.actor, session, account, {
      outer: { blobId: upload.blobId, mailboxIds: { [inbox.id]: true } },
    });
    const email = imported.created?.outer;
    assert(email);
    const importedState = await state();
    const structure = (
      await engine.mail.getMessageStructure(alice.actor, session, account, email.id)
    ).list[0]?.bodyStructure;
    const canonicalPart = structure?.subParts?.[1];
    assert(canonicalPart?.blobId);
    assert(canonicalPart.blobId.startsWith(`p_${email.id}_`));
    const emailParsed = await parseOne(email.blobId);
    const legacy = emailParsed.attachments[0];
    assert(legacy);
    assert.equal(legacy.blobId, canonicalPart.blobId);
    assert.deepEqual(await download(legacy), inner);
    const fromLegacy = await parseOne(legacy.blobId);
    assert.equal(fromLegacy.subject, "Nested café");
    const derived = fromLegacy.attachments[0];
    assert(derived);
    assert(derived.blobId.startsWith(`d1_e_${email.id}_`));
    assert.deepEqual(await download(derived), deep);
    const shared = await engine.mail.parseMessages(bob.actor, bobSession, account, [
      email.blobId,
      legacy.blobId,
      derived.blobId,
    ]);
    assert.equal(Object.keys(shared.parsed ?? {}).length, 3);
    // Same canonical bytes grant access through the Email, never through Alice's upload.
    assert.equal(
      (await engine.mail.parseMessages(bob.actor, bobSession, account, [upload.blobId])).parsed,
      null,
    );

    const malformed = await engine.mail.upload(
      alice.actor,
      session,
      account,
      Buffer.from(
        "Subject: Broken\r\nContent-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG",
      ),
    );
    const blank = await engine.mail.upload(
      alice.actor,
      session,
      account,
      Buffer.from("Subject: Empty\r\nContent-Type: text/plain\r\n\r\n"),
    );
    const mixed = await engine.mail.parseMessages(
      alice.actor,
      session,
      account,
      [email.blobId, "unknown_blob", malformed.blobId, email.blobId, blank.blobId],
      { fetchTextBodyValues: true },
    );
    assert.equal(Object.keys(mixed.parsed ?? {}).length, 2);
    assert.deepEqual(mixed.notParsable, [malformed.blobId]);
    assert.deepEqual(mixed.notFound, ["unknown_blob"]);
    const emptyMessage = mixed.parsed?.[blank.blobId];
    assert(emptyMessage);
    assert.equal(emptyMessage.bodyValues["1"]?.value, "");
    const emptyBody = emptyMessage.textBody[0];
    assert(emptyBody);
    assert.equal((await download(emptyBody)).length, 0);
    const projected = await engine.mail.call(alice.actor, session, [
      ["Email/parse", { accountId: account, blobIds: [upload.blobId], properties: [] }, "empty"],
    ]);
    assert.deepEqual(projected.methodResponses[0]?.[1].parsed, { [upload.blobId]: {} });
    const defaults = await engine.mail.call(alice.actor, session, [
      ["Email/parse", { accountId: account, blobIds: [upload.blobId] }, "default"],
    ]);
    const defaultMessage = (
      defaults.methodResponses[0]?.[1].parsed as Record<string, Record<string, unknown>>
    )?.[upload.blobId];
    assert(defaultMessage);
    assert.equal(Object.keys(defaultMessage).length, 17);
    assert.equal(Object.hasOwn(defaultMessage, "id"), false);
    const rejected = await engine.mail.call(alice.actor, session, [
      [
        "Email/parse",
        { accountId: account, blobIds: [upload.blobId], properties: ["header:From:asDate"] },
        "invalid",
      ],
    ]);
    assert.equal(rejected.methodResponses[0]?.[1].type, "invalidArguments");
    assert.equal(await count(), 1);
    assert.equal(await state(), importedState);

    await engine.management.access.replace(
      tenant,
      account,
      bob.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    await assert.rejects(
      engine.mail.parseMessages(bob.actor, bobSession, account, [email.blobId]),
      (e) => e instanceof EngineError && ["forbidden", "accountNotFound"].includes(e.code),
    );
    const deleted = await engine.mail.call(alice.actor, session, [
      [
        "Email/set",
        { accountId: account, ifInState: await state(), destroy: [email.id] },
        "delete",
      ],
    ]);
    assert.deepEqual(deleted.methodResponses[0]?.[1].destroyed, [email.id]);
    const gone = await engine.mail.parseMessages(alice.actor, session, account, [
      email.blobId,
      legacy.blobId,
      derived.blobId,
    ]);
    assert.equal(gone.parsed, null);
    assert.deepEqual(gone.notFound, [email.blobId, legacy.blobId, derived.blobId]);
    await assert.rejects(
      engine.mail.downloadPart(alice.actor, session, account, derived.blobId, {
        name: "deleted.eml",
        type: "message/global",
      }),
      (e) => e instanceof EngineError && e.code === "notFound",
    );
    assert.equal((await parseOne(upload.blobId)).subject, "Outer message");
    assert.equal(await count(), 0);
  } finally {
    await engine.management.tenants.upsert(
      suffix,
      { displayName: "Synthetic parsing integration", active: false },
      randomUUID(),
    );
  }
});
