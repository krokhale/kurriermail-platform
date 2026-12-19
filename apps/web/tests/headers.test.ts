import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import test from "node:test";
import {
  EngineError,
  type HeaderProjection,
  type HeaderSelector,
  JMAP_PREVIEW,
} from "@kurrier/engine";
import { engineClient } from "../lib/helpers/engine/client";

// New synthetic tenant, imports and reads only. No submission/provider call.
test("canonical SDK headers preserve form, occurrence, MIME scope and current source access", async () => {
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname,
    "/kurriermail_product_test",
  );
  const engine = await engineClient(),
    key = randomUUID();
  const tenant = (
    await engine.management.tenants.upsert(
      key,
      { displayName: "Synthetic headers integration", active: true },
      randomUUID(),
    )
  ).resource.id;
  try {
    const issuer = process.env.KURRIER_AUTH_ISSUER;
    assert(issuer);
    const people = await Promise.all(
      ["alice", "bob"].map(async (name) => {
        const subject = `${name}-${key}`;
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
    const account = (
      await engine.management.accounts.upsert(
        tenant,
        "headers",
        { displayName: "Headers", active: true },
        randomUUID(),
      )
    ).resource.id;
    await engine.management.access.replace(
      tenant,
      account,
      alice.principal,
      { read: true, modify: true, sendAsAddressIds: [] },
      randomUUID(),
    );
    const session = await engine.mail.session(alice.actor);
    const preview = session.capabilities[JMAP_PREVIEW] as
      | { features?: { headerProjections?: boolean }; maxHeaderWorkBytes?: number }
      | undefined;
    assert.equal(preview?.features?.headerProjections, true);
    assert.equal(preview.maxHeaderWorkBytes, 67108864);
    const inbox = (await engine.mail.getMailboxes(alice.actor, session, account)).list.find(
      (folder) => folder.role === "inbox",
    );
    assert(inbox);
    const state = async () =>
      (await engine.mail.getMessageSummaries(alice.actor, session, account, [])).state;
    const originalState = await state();
    const messageId = `headers-${key}@example.invalid`;
    const raw = Buffer.from(
      [
        "From: =?UTF-8*fr?Q?=C3=81l=C3=AFce?= <alice@example.invalid>",
        'To: =?UTF-8*en?Q?=54eam?=: "Bob, B" <bob@example.invalid>, carol@example.invalid;, lone@example.invalid',
        "Subject: =?UTF-8*fr?Q?=43afe=CC=81?=",
        `Message-ID: <${messageId}>`,
        "References: <(comment)first@example.invalid> <second (comment) @ example.invalid> <first@example.invalid>",
        "Date: Mon, 18 Dec 2023 12:34:56 +0530",
        "X-Repeat: first",
        "\tcontinued",
        "x-repeat: second",
        "X-Empty:",
        "X-Placement: prefix=?UTF-8?Q?caf=C3=A9?=suffix",
        "X-Bad-Date: not a date",
        "X-Leap-Date: Sat, 31 Dec 2016 23:59:60 +0000",
        "X-Bad-URLs: not a URI",
        "List-Unsubscribe: <https://example.invalid/leave>, <mailto:leave@example.invalid>",
        "X-Node: outer",
        "MIME-Version: 1.0",
        'Content-Type: multipart/mixed; boundary="headers"',
        "",
        "--headers",
        "Content-Type: text/plain; charset=utf-8",
        "X-Node: text",
        "",
        "Synthetic body.",
        "--headers",
        "Content-Type: message/rfc822",
        'Content-Disposition: attachment; filename="nested.eml"',
        "X-Node: attachment",
        "",
        "From: nested@example.invalid",
        "Subject: Inner message",
        "X-Node: inner",
        "Content-Type: text/plain",
        "",
        "Inner body.",
        "--headers--",
        "",
      ].join("\r\n"),
    );
    const upload = await engine.mail.upload(alice.actor, session, account, raw);
    const malformed = await engine.mail.upload(
      alice.actor,
      session,
      account,
      Buffer.from(
        [
          "From: synthetic@example.invalid",
          "Subject: Header despite malformed body",
          `Message-ID: <broken-${key}@example.invalid>`,
          "X-Repeat: readable",
          "Content-Type: text/plain",
          "Content-Transfer-Encoding: quoted-printable",
          "",
          "=GG",
        ].join("\r\n"),
      ),
    );
    const selectors: HeaderSelector[] = [
      { name: "X-Repeat" },
      { name: "X-Repeat", all: true },
      { name: "x-repeat", form: "Text", all: true },
      { name: "X-Repeat" },
      { name: "X-Empty" },
      { name: "X-Absent" },
      { name: "X-Absent", all: true },
      { name: "Subject", form: "Text" },
      { name: "From", form: "Addresses" },
      { name: "To", form: "GroupedAddresses" },
      { name: "References", form: "MessageIds" },
      { name: "References", form: "MessageIds", all: true },
      { name: "Date", form: "Date" },
      { name: "X-Bad-Date", form: "Date", all: true },
      { name: "X-Leap-Date", form: "Date" },
      { name: "X-Leap-Date", form: "Date", all: true },
      { name: "List-Unsubscribe", form: "URLs" },
      { name: "X-Bad-URLs", form: "URLs" },
      { name: "X-Placement", form: "Text" },
    ];
    const value = (projection: HeaderProjection, name: string, form = "Raw", all = false) => {
      const field = projection.fields.find(
        (field) => field.name === name && field.form === form && field.all === all,
      );
      assert(field);
      return field.value;
    };
    const verify = (projection: HeaderProjection) => {
      assert.equal(projection.fields.length, selectors.length - 1);
      assert.equal(value(projection, "X-Repeat"), " second");
      assert.deepEqual(value(projection, "X-Repeat", "Raw", true), [
        " first\r\n\tcontinued",
        " second",
      ]);
      assert.deepEqual(value(projection, "x-repeat", "Text", true), ["first\tcontinued", "second"]);
      assert.equal(value(projection, "X-Empty"), "");
      assert.equal(value(projection, "X-Absent"), null);
      assert.deepEqual(value(projection, "X-Absent", "Raw", true), []);
      assert.equal(value(projection, "Subject", "Text"), "Café");
      assert.deepEqual(value(projection, "From", "Addresses"), [
        { name: "Álïce", email: "alice@example.invalid" },
      ]);
      assert.deepEqual(value(projection, "To", "GroupedAddresses"), [
        {
          name: "Team",
          addresses: [
            { name: "Bob, B", email: "bob@example.invalid" },
            { name: null, email: "carol@example.invalid" },
          ],
        },
        { name: null, addresses: [{ name: null, email: "lone@example.invalid" }] },
      ]);
      const ids = ["first@example.invalid", "second@example.invalid", "first@example.invalid"];
      assert.deepEqual(value(projection, "References", "MessageIds"), ids);
      assert.deepEqual(value(projection, "References", "MessageIds", true), [ids]);
      const date = value(projection, "Date", "Date");
      assert.equal(typeof date, "string");
      assert.equal(Date.parse(date as string), Date.parse("2023-12-18T07:04:56Z"));
      assert.deepEqual(value(projection, "X-Bad-Date", "Date", true), [null]);
      assert.equal(value(projection, "X-Leap-Date", "Date"), "2016-12-31T23:59:60Z");
      assert.deepEqual(value(projection, "X-Leap-Date", "Date", true), ["2016-12-31T23:59:60Z"]);
      assert.deepEqual(value(projection, "List-Unsubscribe", "URLs"), [
        "https://example.invalid/leave",
        "mailto:leave@example.invalid",
      ]);
      assert.equal(value(projection, "X-Bad-URLs", "URLs"), null);
      assert.equal(value(projection, "X-Placement", "Text"), "prefix=?UTF-8?Q?caf=C3=A9?=suffix");
      assert.deepEqual(
        projection.headers?.filter((header) => header.name.toLowerCase() === "x-repeat"),
        [
          { name: "X-Repeat", value: " first\r\n\tcontinued" },
          { name: "x-repeat", value: " second" },
        ],
      );
    };
    const parsed = await engine.mail.parseMessageHeaders(
      alice.actor,
      session,
      account,
      [upload.blobId, malformed.blobId, upload.blobId, "unknown_blob"],
      selectors,
      { includeRaw: true },
    );
    const parsedGood = parsed.parsed?.[upload.blobId];
    assert(parsedGood);
    verify(parsedGood);
    assert.deepEqual(parsed.notParsable, [malformed.blobId]);
    assert.deepEqual(parsed.notFound, ["unknown_blob"]);
    assert.equal(await state(), originalState);
    const imported = await engine.mail.importMessages(alice.actor, session, account, {
      good: { blobId: upload.blobId, mailboxIds: { [inbox.id]: true } },
      bad: { blobId: malformed.blobId, mailboxIds: { [inbox.id]: true } },
    });
    const good = imported.created?.good,
      bad = imported.created?.bad;
    assert(good && bad);
    const importedState = await state();
    const summariesBefore = await engine.mail.getMessageSummaries(alice.actor, session, account, [
      good.id,
      bad.id,
    ]);
    const missing = randomUUID();
    const got = await engine.mail.getMessageHeaders(
      alice.actor,
      session,
      account,
      [good.id, missing, good.id],
      selectors,
      { includeRaw: true },
    );
    assert.equal(got.list.length, 1);
    assert.deepEqual(got.notFound, [missing]);
    const gotGood = got.list[0];
    assert(gotGood);
    verify(gotGood);
    assert.deepEqual(gotGood.fields, parsedGood.fields);
    const native = await engine.mail.call(alice.actor, session, [
      [
        "Email/get",
        {
          accountId: account,
          ids: [good.id],
          properties: ["header:x-repeat", "header:X-Repeat:all"],
        },
        "native",
      ],
    ]);
    const nativeList = native.methodResponses[0]?.[1].list;
    assert(Array.isArray(nativeList));
    assert.deepEqual(nativeList[0], {
      id: good.id,
      "header:x-repeat": " second",
      "header:X-Repeat:all": [" first\r\n\tcontinued", " second"],
    });
    const badHeaders = await engine.mail.getMessageHeaders(
      alice.actor,
      session,
      account,
      [bad.id],
      [{ name: "X-Repeat", form: "Text" }],
    );
    assert.equal(badHeaders.list[0]?.fields[0]?.value, "readable");
    await assert.rejects(
      engine.mail.getMessages(alice.actor, session, account, [bad.id]),
      (error) => error instanceof EngineError && error.code === "invalidData",
    );
    const structure = await engine.mail.getMessageStructure(alice.actor, session, account, good.id);
    const attached = structure.list[0]?.bodyStructure.subParts?.find(
      (part) => part.type === "message/rfc822",
    );
    assert(attached?.blobId);
    const inner = await engine.mail.parseMessageHeaders(
      alice.actor,
      session,
      account,
      [attached.blobId],
      [{ name: "X-Node", form: "Text" }],
    );
    assert.equal(inner.parsed?.[attached.blobId]?.fields[0]?.value, "inner");
    const scope = await engine.mail.call(alice.actor, session, [
      [
        "Email/get",
        {
          accountId: account,
          ids: [good.id],
          properties: ["id", "bodyStructure", "textBody", "attachments"],
          bodyProperties: ["partId", "blobId", "subParts", "header:X-Node:asText"],
        },
        "scope",
      ],
    ]);
    const scoped = (scope.methodResponses[0]?.[1].list as Record<string, unknown>[])?.[0];
    assert(scoped);
    const root = scoped.bodyStructure as Record<string, unknown>;
    const children = root.subParts as Record<string, unknown>[];
    assert.equal(root["header:X-Node:asText"], "outer");
    assert.equal(children[0]?.["header:X-Node:asText"], "text");
    assert.equal(children[1]?.["header:X-Node:asText"], "attachment");
    assert.equal(children[1]?.blobId, attached.blobId);
    assert.equal(
      (scoped.textBody as Record<string, unknown>[])[0]?.["header:X-Node:asText"],
      "text",
    );
    assert.equal(
      (scoped.attachments as Record<string, unknown>[])[0]?.["header:X-Node:asText"],
      "attachment",
    );
    for (const properties of [
      ["header:Date:asText"],
      ["header:From:asDate"],
      ["header:Resent-Reply-To:asDate"],
      ["header:X-Test:all:asRaw"],
      Array(101).fill("header:X-Test"),
    ]) {
      const invalid = await engine.mail.call(alice.actor, session, [
        ["Email/get", { accountId: account, ids: [], properties }, "invalid"],
      ]);
      assert.equal(invalid.methodResponses[0]?.[0], "error");
      assert.equal(invalid.methodResponses[0]?.[1].type, "invalidArguments");
    }
    await engine.management.access.replace(
      tenant,
      account,
      bob.principal,
      { read: true, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const bobSession = await engine.mail.session(bob.actor);
    const shared = await engine.mail.getMessageHeaders(
      bob.actor,
      bobSession,
      account,
      [good.id],
      selectors,
      { includeRaw: true },
    );
    assert(shared.list[0]);
    verify(shared.list[0]);
    const privateUpload = await engine.mail.parseMessageHeaders(
      bob.actor,
      bobSession,
      account,
      [upload.blobId],
      [],
    );
    assert.equal(privateUpload.parsed, null);
    assert.deepEqual(privateUpload.notFound, [upload.blobId]);
    const sharedParsed = await engine.mail.parseMessageHeaders(
      bob.actor,
      bobSession,
      account,
      [good.blobId],
      selectors,
      { includeRaw: true },
    );
    assert(sharedParsed.parsed?.[good.blobId]);
    verify(sharedParsed.parsed[good.blobId]);
    assert.deepEqual(
      Buffer.from(
        await (
          await engine.mail.download(alice.actor, session, account, good.blobId)
        ).arrayBuffer(),
      ),
      raw,
    );
    assert.equal(await state(), importedState);
    assert.deepEqual(
      await engine.mail.getMessageSummaries(alice.actor, session, account, [good.id, bad.id]),
      summariesBefore,
    );
    await engine.management.access.replace(
      tenant,
      account,
      bob.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    await assert.rejects(
      engine.mail.getMessageHeaders(bob.actor, bobSession, account, [good.id], selectors),
      (error) =>
        error instanceof EngineError && ["forbidden", "accountNotFound"].includes(error.code),
    );
    await assert.rejects(
      engine.mail.parseMessageHeaders(bob.actor, bobSession, account, [good.blobId], selectors),
      (error) =>
        error instanceof EngineError && ["forbidden", "accountNotFound"].includes(error.code),
    );
    const deleted = await engine.mail.call(alice.actor, session, [
      [
        "Email/set",
        { accountId: account, ifInState: await state(), destroy: [good.id, bad.id] },
        "delete",
      ],
    ]);
    assert.deepEqual(
      new Set(deleted.methodResponses[0]?.[1].destroyed as string[]),
      new Set([good.id, bad.id]),
    );
    assert.deepEqual(
      (await engine.mail.getMessageHeaders(alice.actor, session, account, [good.id], [])).notFound,
      [good.id],
    );
    const gone = await engine.mail.parseMessageHeaders(
      alice.actor,
      session,
      account,
      [good.blobId, attached.blobId],
      [],
    );
    assert.equal(gone.parsed, null);
    assert.deepEqual(gone.notFound, [good.blobId, attached.blobId]);
    const surviving = await engine.mail.parseMessageHeaders(
      alice.actor,
      session,
      account,
      [upload.blobId],
      selectors,
      { includeRaw: true },
    );
    assert(surviving.parsed?.[upload.blobId]);
    verify(surviving.parsed[upload.blobId]);
  } finally {
    await engine.management.tenants.upsert(
      key,
      { displayName: "Synthetic headers integration", active: false },
      randomUUID(),
    );
  }
});
