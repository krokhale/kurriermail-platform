import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import test from "node:test";
import { EngineError, type ImportMessagesInput, JMAP_PREVIEW } from "@kurrier/engine";
import { z } from "zod";
import { engineClient } from "../lib/helpers/engine/client";

const digest = (bytes: Buffer) => createHash("sha256").update(bytes).digest("hex");
const errorCode = (code: string) => (error: unknown) =>
  error instanceof EngineError && error.code === code && !error.retryable;
const descriptor = z.object({
  id: z.uuid(),
  blobId: z.string(),
  threadId: z.uuid(),
  size: z.number().int().nonnegative(),
});
const importResult = z.object({
  accountId: z.uuid(),
  oldState: z.string().nullable(),
  newState: z.string(),
  created: z.record(z.string(), descriptor).nullable(),
  notCreated: z
    .record(z.string(), z.object({ type: z.string(), properties: z.array(z.string()).optional() }))
    .nullable(),
});

// Execute only after independently reviewed import runtime and preserving handoff.
// All preparations/mutations belong to this test's new tenant; no mail is submitted.
test("real imports isolate item failures, retain exact sources/dates and preserve current permissions", async () => {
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
      { displayName: "Synthetic import SDK", active: true },
      randomUUID(),
    )
  ).resource.id;
  try {
    const people = [];
    for (const name of ["owner", "uploader"]) {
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
      uploader = people[1];
    assert(owner && uploader);
    const accounts = [];
    for (const name of ["source", "other"])
      accounts.push(
        (
          await engine.management.accounts.upsert(
            tenant,
            name,
            { displayName: `Import ${name}`, active: true },
            randomUUID(),
          )
        ).resource.id,
      );
    const source = accounts[0],
      other = accounts[1];
    assert(source && other);
    for (const account of accounts)
      await engine.management.access.replace(
        tenant,
        account,
        owner.principal,
        { read: true, modify: true, sendAsAddressIds: [] },
        randomUUID(),
      );
    await engine.management.access.replace(
      tenant,
      source,
      uploader.principal,
      { read: true, modify: true, sendAsAddressIds: [] },
      randomUUID(),
    );
    const session = await engine.mail.session(owner.actor);
    // Feature/limits gate precedes any folder, upload or message preparation.
    z.object({
      features: z.object({ import: z.literal(true), durableChanges: z.literal(true) }),
      maxImportSourceBytes: z.literal(16777216),
      maxImportWorkBytes: z.literal(67108864),
    }).parse(session.capabilities[JMAP_PREVIEW]);
    const peerSession = await engine.mail.session(uploader.actor);
    const boxes = await engine.mail.getMailboxes(owner.actor, session, source),
      otherBoxes = await engine.mail.getMailboxes(owner.actor, session, other);
    const inbox = boxes.list.find((row) => row.role === "inbox"),
      foreign = otherBoxes.list.find((row) => row.role === "inbox");
    assert(inbox && foreign);
    const emailState = async () =>
      (await engine.mail.getMessageSummaries(owner.actor, session, source, [])).state;
    const baseline = await emailState();
    const empty = await engine.mail.importMessages(owner.actor, session, source, {}, baseline);
    assert.deepEqual([empty.created, empty.notCreated], [null, null]);
    assert.equal(empty.oldState, baseline);
    assert.equal(empty.newState, baseline);
    const original = Buffer.from(
      `Received: broken trace\r\nReceived: from top.invalid (prefix; note) by receiver.invalid;\r\n\tTue, 02 Jan 2024 03:04:05 +0200 (outer (nested; note))\r\nReceived: from later.invalid; Thu, 02 Jan 2025 03:04:05 +0200\r\nFrom: Café Sender <δοκιμή@example.invalid>\r\nDate: Tue, 01 Jan 2030 00:00:00 +0000\r\nSubject: Import ${key}\r\nMessage-ID: <import-${key}@example.invalid>\r\n\r\nExact Unicode café; #initialInbox remains data.\r\n`,
    );
    const own = await engine.mail.upload(owner.actor, session, source, original),
      hidden = await engine.mail.upload(uploader.actor, peerSession, source, original);
    const metadata = { blobId: own.blobId, mailboxIds: { [inbox.id]: true as const } };
    const request = {
      good: metadata,
      override: { ...metadata, receivedAt: "1969-12-31T23:59:59.999999000000Z" },
      missingBlob: { mailboxIds: { [inbox.id]: true } },
      missingFolder: { blobId: own.blobId },
      wrongType: 7,
      unknown: { ...metadata, extra: true },
      private: { ...metadata, blobId: hidden.blobId },
      unknownBlob: { ...metadata, blobId: `u_${randomUUID()}` },
      foreignFolder: { ...metadata, mailboxIds: { [foreign.id]: true } },
      badKeywords: { ...metadata, keywords: { flag: false } },
      nullDate: { ...metadata, receivedAt: null },
      lostPrecision: { ...metadata, receivedAt: "2026-12-19T00:00:00.1234560001Z" },
    };
    const raw = await engine.mail.call(owner.actor, session, [
      ["Email/import", { accountId: source, emails: request, ifInState: baseline }, "mixed"],
    ]);
    assert.equal(raw.methodResponses.length, 1);
    assert.equal(raw.methodResponses[0]?.[0], "Email/import");
    const mixed = importResult.parse(raw.methodResponses[0]?.[1]);
    assert.equal(mixed.accountId, source);
    assert.equal(mixed.oldState, baseline);
    assert.notEqual(mixed.newState, baseline);
    assert.deepEqual(Object.keys(mixed.created ?? {}).sort(), ["good", "override"]);
    assert.deepEqual(
      new Set([...Object.keys(mixed.created ?? {}), ...Object.keys(mixed.notCreated ?? {})]),
      new Set(Object.keys(request)),
    );
    const propertyFor = {
      missingBlob: "blobId",
      missingFolder: "mailboxIds",
      private: "blobId",
      unknownBlob: "blobId",
      foreignFolder: "mailboxIds",
      badKeywords: "keywords",
      nullDate: "receivedAt",
      lostPrecision: "receivedAt",
    };
    for (const [name, field] of Object.entries(propertyFor))
      assert.deepEqual(mixed.notCreated?.[name], {
        type: "invalidProperties",
        properties: [field],
      });
    for (const name of ["wrongType", "unknown"])
      assert.equal(mixed.notCreated?.[name]?.type, "invalidProperties");
    const first = mixed.created?.good,
      overridden = mixed.created?.override;
    assert(first && overridden && first.id !== overridden.id);
    const initiallyRead = await engine.mail.getMessageSummaries(owner.actor, session, source, [
      first.id,
      overridden.id,
    ]);
    const found = new Map(initiallyRead.list.map((row) => [row.id, row]));
    assert.equal(found.get(first.id)?.receivedAt, "2024-01-02T01:04:05Z");
    assert.equal(found.get(overridden.id)?.receivedAt, "1969-12-31T23:59:59.999999Z");
    assert.equal(found.get(first.id)?.from?.[0]?.email, "δοκιμή@example.invalid");
    assert.equal(first.threadId, overridden.threadId);
    const rawBytes = async (blobId: string) =>
      Buffer.from(
        await (await engine.mail.download(owner.actor, session, source, blobId)).arrayBuffer(),
      );
    assert.equal(digest(await rawBytes(first.blobId)), digest(original));
    // An initial cursor from the earlier immutable producer remains usable.
    const changes = await engine.mail.messageChanges(owner.actor, session, source, baseline);
    assert.deepEqual(new Set(changes.created), new Set([first.id, overridden.id]));
    const failed = await engine.mail.importMessages(
      owner.actor,
      session,
      source,
      { absent: { ...metadata, blobId: `u_${randomUUID()}` } },
      mixed.newState,
    );
    assert.equal(failed.created, null);
    assert.equal(failed.newState, mixed.newState);
    assert.equal(failed.oldState, mixed.newState);
    assert.deepEqual(failed.notCreated?.absent, {
      type: "invalidProperties",
      properties: ["blobId"],
    });
    await assert.rejects(
      engine.mail.importMessages(owner.actor, session, source, { stale: metadata }, baseline),
      errorCode("stateMismatch"),
    );
    assert.equal(await emailState(), mixed.newState);

    // Native codec compatibility oracle only: the SDK itself never decodes states.
    const payload = Buffer.from(mixed.newState, "base64url").toString("utf8");
    assert.match(payload, new RegExp(`^v1:${source}:Email:[0-9]+$`));
    const alias = Buffer.from(payload.replace(/:([0-9]+)$/, ":+00$1")).toString("base64url");
    const longKey = "k".repeat(255);
    const duplicateInput: ImportMessagesInput = Object.freeze({
      [longKey]: Object.freeze({ ...metadata, keywords: Object.freeze({ custom: true as const }) }),
      twin: Object.freeze({ ...metadata, keywords: Object.freeze({ $flagged: true as const }) }),
      yearZero: Object.freeze({
        ...metadata,
        receivedAt: "0000-01-01T01:00:00.000001000000+01:00",
      }),
    });
    const inputBefore = structuredClone(duplicateInput);
    const duplicate = await engine.mail.importMessages(
      owner.actor,
      session,
      source,
      duplicateInput,
      alias,
    );
    assert.deepEqual(duplicateInput, inputBefore);
    assert.equal(duplicate.oldState, mixed.newState);
    assert.notEqual(duplicate.oldState, alias);
    const one = duplicate.created?.[longKey],
      twin = duplicate.created?.twin,
      yearZero = duplicate.created?.yearZero;
    assert(one && twin && yearZero);
    assert.equal(new Set([one.id, twin.id, yearZero.id]).size, 3);
    assert.equal(one.threadId, first.threadId);
    assert.equal(twin.threadId, first.threadId);
    const duplicates = await engine.mail.getMessageSummaries(owner.actor, session, source, [
      one.id,
      twin.id,
      yearZero.id,
    ]);
    assert.equal(
      duplicates.list.find((row) => row.id === yearZero.id)?.receivedAt,
      "0000-01-01T00:00:00.000001Z",
    );
    const flagged = await engine.mail.setMessages(owner.actor, session, source, {
      ifInState: duplicate.newState,
      update: { [one.id]: { "keywords/$seen": true } },
    });
    const afterFlag = await engine.mail.getMessageSummaries(owner.actor, session, source, [
      one.id,
      twin.id,
    ]);
    assert.equal(afterFlag.list.find((row) => row.id === one.id)?.keywords.$seen, true);
    assert.equal(afterFlag.list.find((row) => row.id === twin.id)?.keywords.$seen, undefined);
    assert.equal(afterFlag.list.find((row) => row.id === twin.id)?.keywords.$flagged, true);
    for (const blob of [one.blobId, twin.blobId])
      assert.equal(digest(await rawBytes(blob)), digest(original));

    // Resolve mailbox references per item; collisions/unresolved aliases spare good neighbors.
    const batch = await engine.mail.call(
      owner.actor,
      session,
      [
        [
          "Mailbox/set",
          { accountId: source, create: { folder: { name: "Import reference target" } } },
          "box",
        ],
        [
          "Email/import",
          {
            accountId: source,
            ifInState: flagged.newState,
            emails: {
              referenced: {
                ...metadata,
                mailboxIds: { "#folder": true },
                keywords: { "#initialInbox": true },
              },
              collision: { ...metadata, mailboxIds: { "#initialInbox": true, [inbox.id]: true } },
              unresolved: { ...metadata, mailboxIds: { "#absent": true } },
              untouchedBlob: { ...metadata, blobId: "#initialInbox" },
            },
          },
          "import",
        ],
        [
          "Email/prepareReply",
          {
            accountId: source,
            "#emailId": {
              resultOf: "import",
              name: "Email/import",
              path: "/created/referenced/id",
            },
          },
          "reply",
        ],
      ],
      { createdIds: { initialInbox: inbox.id } },
    );
    assert.deepEqual(
      batch.methodResponses.map((row) => row[0]),
      ["Mailbox/set", "Email/import", "Email/prepareReply"],
    );
    const imported = importResult.parse(batch.methodResponses[1]?.[1]);
    const referenced = imported.created?.referenced;
    assert(referenced);
    assert.deepEqual(Object.keys(imported.created ?? {}), ["referenced"]);
    for (const name of ["collision", "unresolved"])
      assert.deepEqual(imported.notCreated?.[name], {
        type: "invalidProperties",
        properties: ["mailboxIds"],
      });
    assert.deepEqual(imported.notCreated?.untouchedBlob, {
      type: "invalidProperties",
      properties: ["blobId"],
    });
    assert.equal(batch.createdIds?.referenced, referenced.id);
    assert.equal(batch.methodResponses[2]?.[1].emailId, referenced.id);
    assert.equal(
      (await engine.mail.getMessageSummaries(owner.actor, session, source, [referenced.id])).list[0]
        ?.keywords["#initialInbox"],
      true,
    );

    const noTraceRaw = Buffer.from(
      `From: fallback@example.invalid\r\nDate: Tue, 01 Jan 1904 00:00:00 +0000\r\nSubject: Fallback ${key}\r\nMessage-ID: <fallback-${key}@example.invalid>\r\n\r\nNo Received trace.\r\n`,
    );
    const fallbackBlob = await engine.mail.upload(owner.actor, session, source, noTraceRaw);
    const start = Date.now();
    const fallback = await engine.mail.importMessages(
      owner.actor,
      session,
      source,
      {
        a: { ...metadata, blobId: fallbackBlob.blobId },
        b: { ...metadata, blobId: fallbackBlob.blobId },
      },
      imported.newState,
    );
    const end = Date.now();
    const fa = fallback.created?.a,
      fb = fallback.created?.b;
    assert(fa && fb);
    const fallbackReads = await engine.mail.getMessageSummaries(owner.actor, session, source, [
      fa.id,
      fb.id,
    ]);
    const dates = fallbackReads.list.map((row) => row.receivedAt);
    assert.equal(dates.length, 2);
    assert.equal(dates[0], dates[1]);
    assert(Date.parse(dates[0] ?? "") >= start - 5000 && Date.parse(dates[0] ?? "") <= end + 5000);

    const brokenRaw = Buffer.from(
      `Subject: Header recovery ${key}\r\nMessage-ID: <broken-${key}@example.invalid>\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nbroken=GG\r\n`,
    );
    const brokenBlob = await engine.mail.upload(owner.actor, session, source, brokenRaw);
    const broken = await engine.mail.importMessages(
      owner.actor,
      session,
      source,
      { broken: { ...metadata, blobId: brokenBlob.blobId } },
      fallback.newState,
    );
    const brokenItem = broken.created?.broken;
    assert(brokenItem);
    assert.equal(
      (await engine.mail.getMessageSummaries(owner.actor, session, source, [brokenItem.id])).list[0]
        ?.subject,
      `Header recovery ${key}`,
    );
    assert.equal(digest(await rawBytes(brokenItem.blobId)), digest(brokenRaw));
    await assert.rejects(
      engine.mail.getMessages(owner.actor, session, source, [brokenItem.id]),
      errorCode("invalidData"),
    );
    const all = [first, overridden, one, twin, yearZero, referenced, fa, fb, brokenItem];
    const snapshot = async () => ({
      messages: await engine.mail.getMessageSummaries(
        owner.actor,
        session,
        source,
        all.map((row) => row.id),
      ),
      folders: await engine.mail.getMailboxes(owner.actor, session, source),
      threads: await engine.mail.getThreads(owner.actor, session, source, [
        ...new Set(all.map((row) => row.threadId)),
      ]),
      other: await engine.mail.getMailboxes(owner.actor, session, other),
      hash: digest(await rawBytes(first.blobId)),
    });
    const before = await snapshot();
    const overflow = await engine.mail.call(owner.actor, session, [
      [
        "Email/import",
        {
          accountId: source,
          emails: Object.fromEntries(Array.from({ length: 101 }, (_, n) => [String(n), metadata])),
        },
        "overflow",
      ],
    ]);
    assert.equal(overflow.methodResponses[0]?.[0], "error");
    assert.equal(overflow.methodResponses[0]?.[1].type, "requestTooLarge");
    const allFailed = await engine.mail.call(owner.actor, session, [
      [
        "Email/import",
        {
          accountId: source,
          ifInState: before.messages.state,
          emails: { unknown: { ...metadata, blobId: `u_${randomUUID()}` }, invalid: false },
        },
        "failed",
      ],
    ]);
    const rejected = importResult.parse(allFailed.methodResponses[0]?.[1]);
    assert.equal(rejected.created, null);
    assert.equal(rejected.oldState, rejected.newState);
    assert.deepEqual(await snapshot(), before);
    await engine.management.access.replace(
      tenant,
      source,
      uploader.principal,
      { read: true, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const afterAcl = await snapshot();
    await assert.rejects(
      engine.mail.importMessages(uploader.actor, peerSession, source, {
        denied: { ...metadata, blobId: hidden.blobId },
      }),
      errorCode("forbidden"),
    );
    assert.deepEqual(await snapshot(), afterAcl);
    await engine.management.access.replace(
      tenant,
      source,
      uploader.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const afterRevoke = await snapshot();
    await assert.rejects(
      engine.mail.importMessages(
        uploader.actor,
        peerSession,
        source,
        { denied: { ...metadata, blobId: `u_${randomUUID()}` } },
        "bounded-unknown",
      ),
      errorCode("accountNotFound"),
    );
    assert.deepEqual(await snapshot(), afterRevoke);
  } finally {
    await engine.management.tenants.upsert(
      key,
      { displayName: "Synthetic import SDK", active: false },
      randomUUID(),
    );
  }
});
