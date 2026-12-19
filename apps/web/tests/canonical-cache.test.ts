import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { lstat, open, readFile } from "node:fs/promises";
import path from "node:path";
import test from "node:test";
import { isDeepStrictEqual } from "node:util";
import {
  type Actor,
  type CopyInput,
  type DraftInput,
  type EmailSummary,
  type EngineClient,
  EngineError,
  JMAP_PREVIEW,
  type JmapSession,
} from "@kurrier/engine";
import { z } from "zod";
import { engineClient } from "../lib/helpers/engine/client";

const policy = "canonical-header-cache-v2";
const label = "Synthetic canonical-cache qualification";
const fields = {
  subject: { name: "Subject", form: "Text" },
  from: { name: "From", form: "Addresses" },
  to: { name: "To", form: "Addresses" },
  cc: { name: "Cc", form: "Addresses" },
  bcc: { name: "Bcc", form: "Addresses" },
  replyTo: { name: "Reply-To", form: "Addresses" },
  sender: { name: "Sender", form: "Addresses" },
  messageId: { name: "Message-ID", form: "MessageIds" },
  inReplyTo: { name: "In-Reply-To", form: "MessageIds" },
  references: { name: "References", form: "MessageIds" },
  sentAt: { name: "Date", form: "Date" },
} as const;
const keys = Object.keys(fields) as (keyof typeof fields)[];
const conveniences = z.record(z.enum(keys), z.json());
const rowSchema = z.object({
  label: z.string(),
  id: z.uuid(),
  blobId: z.string(),
  threadId: z.uuid(),
  before: conveniences,
  canonical: conveniences,
  stable: z.json(),
  body: z.json(),
  raw: z.object({ size: z.number().int().nonnegative(), sha256: z.string().length(64) }),
});
const accountSchema = z.object({
  id: z.uuid(),
  inbox: z.uuid(),
  drafts: z.uuid(),
  rows: z.array(rowSchema).min(1).max(40),
});
const accountObservation = z.object({
  emailState: z.string(),
  threads: z.json(),
  mailboxes: z.json(),
});
const actorSchema = z.object({ tenantId: z.uuid(), authIssuer: z.url(), authSubject: z.string() });
const storedDraft = z
  .object({
    identityId: z.uuid(),
    from: z.object({ email: z.email(), name: z.string() }),
    to: z.array(z.object({ email: z.email() })),
    subject: z.string(),
    body: z.string(),
    mutationId: z.uuid(),
    draftsId: z.uuid(),
  })
  .strict();
const storedCopy = z
  .object({
    mutationId: z.uuid(),
    fromAccountId: z.uuid(),
    accountId: z.uuid(),
    create: z.record(
      z.string(),
      z.object({ id: z.uuid(), mailboxIds: z.record(z.uuid(), z.literal(true)) }).strict(),
    ),
  })
  .strict();
const receiptSchema = z.object({
  version: z.literal(1),
  policy: z.literal(policy),
  engineOrigin: z.url(),
  key: z.uuid(),
  tenant: z.uuid(),
  actor: actorSchema,
  peer: actorSchema,
  principal: z.uuid(),
  peerPrincipal: z.uuid(),
  identity: z.uuid(),
  address: z.email(),
  source: accountSchema,
  target: accountSchema,
  frozenDraft: storedDraft,
  draftResult: z.json(),
  frozenCopy: storedCopy,
  copyResult: z.json(),
  sourceBeforeUpgrade: accountObservation,
  queryStateBeforeUpgrade: z.string(),
});
type Receipt = z.infer<typeof receiptSchema>;
type Account = z.infer<typeof accountSchema>;
type Row = z.infer<typeof rowSchema>;
function json(value: unknown) {
  return z.json().parse(JSON.parse(JSON.stringify(value)));
}
function hash(bytes: Buffer) {
  return { size: bytes.length, sha256: createHash("sha256").update(bytes).digest("hex") };
}
async function privateJson(file: string) {
  const stat = await lstat(file);
  assert(
    path.isAbsolute(file) &&
      stat.isFile() &&
      !stat.isSymbolicLink() &&
      stat.size <= 4 * 1024 * 1024,
  );
  assert.equal(stat.uid, process.getuid?.());
  assert.equal(stat.mode & 0o077, 0);
  return JSON.parse(await readFile(file, "utf8")) as unknown;
}
async function writePrivate(file: string, value: unknown) {
  assert(path.isAbsolute(file));
  const directory = await lstat(path.dirname(file));
  assert(directory.isDirectory() && !directory.isSymbolicLink());
  assert.equal(directory.uid, process.getuid?.());
  assert.equal(directory.mode & 0o077, 0);
  const handle = await open(file, "wx", 0o600);
  try {
    await handle.writeFile(`${JSON.stringify(value)}\n`);
  } finally {
    await handle.close();
  }
}
function selected(row: object) {
  const value = row as Record<string, unknown>;
  return conveniences.parse(Object.fromEntries(keys.map((key) => [key, value[key]])));
}
function stable(row: EmailSummary) {
  return json({
    id: row.id,
    blobId: row.blobId,
    threadId: row.threadId,
    mailboxIds: row.mailboxIds,
    keywords: row.keywords,
    size: row.size,
    receivedAt: row.receivedAt,
    preview: row.preview,
    hasAttachment: row.hasAttachment,
  });
}
function contextFeature(session: JmapSession) {
  return z
    .object({ features: z.object({ replyParentContext: z.literal(true) }) })
    .safeParse(session.capabilities[JMAP_PREVIEW]).success;
}
async function bodyProof(
  engine: EngineClient,
  actor: Actor,
  session: JmapSession,
  account: string,
  id: string,
  broken: boolean,
) {
  if (broken) {
    await assert.rejects(
      engine.mail.getMessages(actor, session, account, [id]),
      (error) => error instanceof EngineError && error.code === "invalidData",
    );
    return json({ error: "invalidData" });
  }
  const email = (
    await engine.mail.getMessages(actor, session, account, [id], { fetchAllBodyValues: true })
  ).list[0];
  const structure = (await engine.mail.getMessageStructure(actor, session, account, id, true))
    .list[0]?.bodyStructure;
  assert(email && structure);
  const pending = [structure];
  let leaf = pending.pop();
  while (leaf && !leaf.blobId) {
    pending.push(...(leaf.subParts ?? []).slice().reverse());
    leaf = pending.pop();
  }
  assert(leaf?.blobId);
  const part = Buffer.from(
    await (
      await engine.mail.downloadPart(actor, session, account, leaf.blobId, {
        name: "synthetic.txt",
        type: leaf.type,
      })
    ).arrayBuffer(),
  );
  return json({
    textBody: email.textBody,
    htmlBody: email.htmlBody,
    attachments: email.attachments,
    bodyValues: email.bodyValues,
    structure,
    part: hash(part),
  });
}
async function capture(
  engine: EngineClient,
  actor: Actor,
  session: JmapSession,
  account: string,
  rows: { id: string; label: string }[],
): Promise<Row[]> {
  const summary = await engine.mail.getMessageSummaries(
    actor,
    session,
    account,
    rows.map((row) => row.id),
  );
  assert.equal(summary.list.length, rows.length);
  const headers = await engine.mail.getMessageHeaders(
    actor,
    session,
    account,
    rows.map((row) => row.id),
    Object.values(fields),
  );
  const captured = [];
  for (const row of rows) {
    const item = summary.list.find((item) => item.id === row.id),
      projected = headers.list.find((item) => item.id === row.id);
    assert(item && projected && projected.fields.length === keys.length);
    const canonical = conveniences.parse(
      Object.fromEntries(projected.fields.map((field, index) => [keys[index], field.value])),
    );
    const raw = Buffer.from(
      await (await engine.mail.download(actor, session, account, item.blobId)).arrayBuffer(),
    );
    captured.push(
      rowSchema.parse({
        ...row,
        blobId: item.blobId,
        threadId: item.threadId,
        before: selected(item),
        canonical,
        stable: stable(item),
        raw: hash(raw),
        body: await bodyProof(
          engine,
          actor,
          session,
          account,
          item.id,
          row.label.includes("broken"),
        ),
      }),
    );
  }
  return captured;
}
async function immutableAccount(
  engine: EngineClient,
  actor: Actor,
  session: JmapSession,
  account: Account,
) {
  const messages = await engine.mail.getMessageSummaries(
    actor,
    session,
    account.id,
    account.rows.map((row) => row.id),
  );
  return json({
    emailState: messages.state,
    threads: await engine.mail.getThreads(actor, session, account.id, [
      ...new Set(messages.list.map((row) => row.threadId)),
    ]),
    mailboxes: await engine.mail.getMailboxes(actor, session, account.id),
  });
}
async function importRaw(
  engine: EngineClient,
  actor: Actor,
  session: JmapSession,
  account: string,
  mailbox: string,
  raw: string,
  draft = false,
) {
  const upload = await engine.mail.upload(actor, session, account, Buffer.from(raw));
  const imported = await engine.mail.importMessages(actor, session, account, {
    item: {
      blobId: upload.blobId,
      mailboxIds: { [mailbox]: true },
      ...(draft ? { keywords: { $draft: true, $seen: true } } : {}),
    },
  });
  const created = imported.created?.item;
  assert(created);
  return created.id;
}
function fixtures(key: string, address: string) {
  const plain = (headers: string[], body = "Exact synthetic body.\r\n") =>
    `${[...headers, "Content-Type: text/plain; charset=utf-8", "", body].join("\r\n")}`;
  const ordinary = (subject: string, id: string, date?: string) =>
    plain([
      "From: Sender <sender@example.invalid>",
      `Subject: ${subject}`,
      `Message-ID: <${id}-${key}@example.invalid>`,
      ...(date ? [`Date: ${date}`] : []),
    ]);
  return [
    {
      label: "root",
      raw: plain([
        "From: Old <old@example.invalid>",
        "From: =?UTF-8*fr?Q?=C3=81l=C3=AFce?= <one@example.invalid>",
        "Subject: Legacy thread",
        "Subject: =?UTF-8?Q?Cafe=CC=81?=",
        `Message-ID: <old-root-${key}@example.invalid>`,
        `Message-ID: <new-root-${key}@example.invalid>`,
        "References: <old-ancestor@example.invalid>",
        "References: <canonical (comment) @ example.invalid>",
        "Date: Wed, 31 Dec 1969 23:59:59 +0000",
        "Date: Sat, 31 Dec 2016 23:59:60 +0000",
      ]),
    },
    {
      label: "reply",
      raw: plain([
        "From: Two <two@example.invalid>",
        "Subject: Re: Legacy thread",
        `Message-ID: <reply-${key}@example.invalid>`,
        `References: <old-root-${key}@example.invalid>`,
      ]),
    },
    {
      label: "no-id",
      raw: plain([
        "From: Sender <sender@example.invalid>",
        "Subject: No typed parent ID",
        'Message-ID: <"quoted"@example.invalid>',
      ]),
    },
    {
      label: "equal",
      raw: plain([
        "Subject: Equal projection",
        "From: One <one@example.invalid>",
        "To: Two <two@example.invalid>",
        "Cc: Three <three@example.invalid>",
        "Bcc: Four <four@example.invalid>",
        "Reply-To: Five <five@example.invalid>",
        "Sender: Six <six@example.invalid>",
        `Message-ID: <equal-${key}@example.invalid>`,
        "In-Reply-To: <parent@example.invalid>",
        "References: <ancestor@example.invalid>",
        "Date: Thu, 01 Jan 1970 00:00:00 +0000",
      ]),
    },
    {
      label: "broken",
      raw: "Subject: =?UTF-8?Q?caf=C3=A9?=\r\nContent-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG",
    },
    {
      label: "date-before",
      raw: ordinary("Date-order cache", "before", "Sat, 31 Dec 2016 23:59:59 +0000"),
    },
    {
      label: "date-leap",
      raw: ordinary("Date-order cache", "leap", "Sat, 31 Dec 2016 23:59:60 +0000"),
    },
    {
      label: "date-offset",
      raw: ordinary("Date-order cache", "offset", "Sun, 01 Jan 2017 00:59:60 +0100"),
    },
    {
      label: "date-after",
      raw: ordinary("Date-order cache", "after", "Sun, 01 Jan 2017 00:00:00 +0000"),
    },
    {
      label: "legacy-draft",
      raw: plain([
        `From: ${address}`,
        "To: receiver@example.invalid",
        "Subject: Old draft",
        "Subject: Cafe\u0301 draft",
        `Message-ID: <first-draft-${key}@example.invalid>`,
        `Message-ID: <last-draft-${key}@example.invalid>`,
      ]),
    },
  ];
}
async function prepare(engine: EngineClient, origin: string, file: string) {
  for (const suffix of [
    "",
    ".reservation.json",
    ".tenant.json",
    ".source.scope.json",
    ".target.scope.json",
    ".mixed.json",
  ])
    await assert.rejects(lstat(`${file}${suffix}`), { code: "ENOENT" });
  const key = randomUUID(),
    tenantIntent = randomUUID();
  await writePrivate(`${file}.reservation.json`, {
    key,
    tenantIntent,
    policy,
    engineOrigin: origin,
  });
  let tenant: string | undefined;
  try {
    tenant = (
      await engine.management.tenants.upsert(
        key,
        { displayName: label, active: true },
        tenantIntent,
      )
    ).resource.id;
    await writePrivate(`${file}.tenant.json`, { key, tenant, policy });
    const issuer = z.url().parse(process.env.KURRIER_AUTH_ISSUER);
    const people = [];
    for (const name of ["owner", "peer"]) {
      const subject = `canonical-${name}-${key}`;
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
      peer = people[1];
    assert(owner && peer);
    const accounts = [];
    for (const name of ["source", "target"]) {
      const id = (
        await engine.management.accounts.upsert(
          tenant,
          name,
          { displayName: name, active: true },
          randomUUID(),
        )
      ).resource.id;
      await engine.management.access.replace(
        tenant,
        id,
        owner.principal,
        { read: true, modify: true, sendAsAddressIds: [] },
        randomUUID(),
      );
      accounts.push(id);
    }
    const sourceId = accounts[0],
      targetId = accounts[1];
    assert(sourceId && targetId);
    await engine.management.access.replace(
      tenant,
      sourceId,
      peer.principal,
      { read: true, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const address = `canonical-${key}@example.invalid`;
    const identity = (
      await engine.management.addresses.upsert(
        tenant,
        "sender",
        { accountId: sourceId, email: address, active: true },
        randomUUID(),
      )
    ).resource.id;
    await engine.management.access.replace(
      tenant,
      sourceId,
      owner.principal,
      { read: true, modify: true, sendAsAddressIds: [identity] },
      randomUUID(),
    );
    const session = await engine.mail.session(owner.actor);
    assert.equal(contextFeature(session), false, "Prepare must precede schema9 runtime");
    const folders = await engine.mail.getMailboxes(owner.actor, session, sourceId);
    const inbox = folders.list.find((row) => row.role === "inbox")?.id,
      drafts = folders.list.find((row) => row.role === "drafts")?.id;
    const targetFolders = await engine.mail.getMailboxes(owner.actor, session, targetId);
    const targetInbox = targetFolders.list.find((row) => row.role === "inbox")?.id,
      targetDrafts = targetFolders.list.find((row) => row.role === "drafts")?.id;
    assert(inbox && drafts && targetInbox && targetDrafts);
    const ids = [];
    for (const row of fixtures(key, address))
      ids.push({
        label: row.label,
        id: await importRaw(
          engine,
          owner.actor,
          session,
          sourceId,
          row.label === "legacy-draft" ? drafts : inbox,
          row.raw,
          row.label === "legacy-draft",
        ),
      });
    const frozenDraft: DraftInput = {
      identityId: identity,
      from: { email: address, name: "source" },
      to: [{ email: "receiver@example.invalid" }],
      subject: "Stable cached intent",
      body: "Frozen synthetic draft.\n",
      mutationId: randomUUID(),
      draftsId: drafts,
    };
    const draftResult = await engine.mail.saveDraft(owner.actor, session, sourceId, frozenDraft);
    ids.push({ label: "frozen-draft", id: draftResult.id });
    const sourceRows = await capture(engine, owner.actor, session, sourceId, ids);
    const root = sourceRows.find((row) => row.label === "root"),
      reply = sourceRows.find((row) => row.label === "reply"),
      broken = sourceRows.find((row) => row.label === "broken"),
      equal = sourceRows.find((row) => row.label === "equal");
    assert(root && reply && broken && equal);
    assert.equal(root.threadId, reply.threadId);
    assert.deepEqual(
      equal.before,
      equal.canonical,
      "The equal-view cohort must genuinely be equal",
    );
    assert(!isDeepStrictEqual(root.before, root.canonical));
    const oldPrepared = await engine.mail.prepareReply(owner.actor, session, sourceId, root.id);
    assert.equal(Object.hasOwn(oldPrepared, "replyContext"), false);
    const frozenCopy: CopyInput = {
      mutationId: randomUUID(),
      fromAccountId: sourceId,
      accountId: targetId,
      create: {
        root: { id: root.id, mailboxIds: { [targetInbox]: true } },
        broken: { id: broken.id, mailboxIds: { [targetInbox]: true } },
      },
    };
    const copyResult = await engine.mail.copyMessages(owner.actor, session, frozenCopy);
    const copiedRoot = copyResult.copy.created?.root?.id,
      copiedBroken = copyResult.copy.created?.broken?.id;
    assert(copiedRoot && copiedBroken);
    const targetRows = await capture(engine, owner.actor, session, targetId, [
      { id: copiedRoot, label: "copied-root" },
      { id: copiedBroken, label: "copied-broken" },
    ]);
    const source = { id: sourceId, inbox, drafts, rows: sourceRows };
    const receipt = receiptSchema.parse({
      version: 1,
      policy,
      engineOrigin: origin,
      key,
      tenant,
      actor: owner.actor,
      principal: owner.principal,
      peer: peer.actor,
      peerPrincipal: peer.principal,
      identity,
      address,
      source,
      target: { id: targetId, inbox: targetInbox, drafts: targetDrafts, rows: targetRows },
      frozenDraft,
      draftResult: json(draftResult),
      frozenCopy,
      copyResult: json(copyResult),
      sourceBeforeUpgrade: await immutableAccount(engine, owner.actor, session, source),
      queryStateBeforeUpgrade: (
        await engine.mail.queryMessages(owner.actor, session, sourceId, {
          filter: { inMailbox: inbox, subject: "Date-order cache" },
          sort: [{ property: "sentAt", isAscending: true }],
          limit: 100,
        })
      ).queryState,
    });
    await writePrivate(file, receipt);
    for (const [name, account] of [
      ["source", receipt.source],
      ["target", receipt.target],
    ] as const)
      await writePrivate(`${file}.${name}.scope.json`, {
        application: "kurriermail",
        tenantId: tenant,
        accountId: account.id,
      });
  } catch (error) {
    if (tenant)
      await engine.management.tenants.upsert(
        key,
        { displayName: label, active: false },
        randomUUID(),
      );
    throw error;
  }
}

const mixedSchema = z.object({
  version: z.literal(1),
  policy: z.literal(policy),
  tenant: z.uuid(),
  source: accountSchema,
  target: accountSchema,
  expectedEligible: z.object({
    source: z.number().int().positive(),
    target: z.number().int().positive(),
  }),
  sourceBeforeApply: accountObservation,
  targetBeforeApply: accountObservation,
});
type Mixed = z.infer<typeof mixedSchema>;
function rootRow(account: Account, name: string) {
  const value = account.rows.find((row) => row.label === name);
  assert(value);
  return value;
}
function makeDraft(r: Receipt, value: Partial<DraftInput> = {}): DraftInput {
  return {
    identityId: r.identity,
    from: { email: r.address, name: "source" },
    to: [{ email: "receiver@example.invalid" }],
    subject: "Synthetic context",
    body: "A local synthetic draft.\n",
    mutationId: randomUUID(),
    draftsId: r.source.drafts,
    ...value,
  };
}
async function mixed(engine: EngineClient, file: string, r: Receipt) {
  await assert.rejects(lstat(`${file}.mixed.json`), { code: "ENOENT" });
  await assert.rejects(lstat(`${file}.mixed.reservation.json`), { code: "ENOENT" });
  const session = await engine.mail.session(r.actor);
  assert(contextFeature(session), "Mixed phase requires the reviewed schema9 runtime");
  await writePrivate(`${file}.mixed.reservation.json`, {
    policy,
    tenant: r.tenant,
    phase: "mixed",
  });
  assert.deepEqual(
    await immutableAccount(engine, r.actor, session, r.source),
    r.sourceBeforeUpgrade,
  );
  const upgradedQuery = await engine.mail.queryMessages(r.actor, session, r.source.id, {
    filter: { inMailbox: r.source.inbox, subject: "Date-order cache" },
    sort: [{ property: "sentAt", isAscending: true }],
    limit: 100,
  });
  assert.notEqual(
    upgradedQuery.queryState,
    r.queryStateBeforeUpgrade,
    "Query policy changed without rewriting existing mail state",
  );
  const original = rootRow(r.source, "root");
  const legacySummary = (
    await engine.mail.getMessageSummaries(r.actor, session, r.source.id, [original.id])
  ).list[0];
  const legacyFull = (await engine.mail.getMessages(r.actor, session, r.source.id, [original.id]))
    .list[0];
  assert(legacySummary && legacyFull);
  assert.deepEqual(selected(legacySummary), original.before);
  assert.deepEqual(selected(legacyFull), original.before);
  const rawParsed = (
    await engine.mail.parseMessages(r.actor, session, r.source.id, [original.blobId])
  ).parsed?.[original.blobId];
  assert(rawParsed);
  assert.deepEqual(selected(rawParsed), original.canonical);
  const prepared = await engine.mail.prepareReply(r.actor, session, r.source.id, original.id);
  assert.equal(prepared.replyContext, null);
  const beforeRejection = (await engine.mail.getMessageSummaries(r.actor, session, r.source.id, []))
    .state;
  await assert.rejects(
    engine.mail.saveDraft(
      r.actor,
      session,
      r.source.id,
      makeDraft(r, {
        subject: prepared.subject,
        inReplyTo: prepared.inReplyTo,
        references: prepared.references,
        replyContext: { parentEmailId: original.id },
      }),
    ),
    (error) => error instanceof EngineError && error.code === "invalidReplyContext",
  );
  assert.equal(
    (await engine.mail.getMessageSummaries(r.actor, session, r.source.id, [])).state,
    beforeRejection,
  );
  assert.deepEqual(
    json(await engine.mail.saveDraft(r.actor, session, r.source.id, r.frozenDraft)),
    r.draftResult,
  );
  assert.deepEqual(
    json(await engine.mail.copyMessages(r.actor, session, r.frozenCopy)),
    r.copyResult,
  );
  const legacyCopy = await engine.mail.copyMessages(r.actor, session, {
    mutationId: randomUUID(),
    fromAccountId: r.source.id,
    accountId: r.target.id,
    create: { legacy: { id: original.id, mailboxIds: { [r.target.inbox]: true } } },
  });
  const legacyId = legacyCopy.copy.created?.legacy?.id;
  assert(legacyId);
  await writePrivate(`${file}.mixed.legacy-copy.json`, { id: legacyId, result: legacyCopy });
  const legacyCopyFull = (await engine.mail.getMessages(r.actor, session, r.target.id, [legacyId]))
    .list[0];
  assert(legacyCopyFull);
  assert.deepEqual(selected(legacyCopyFull), original.before);
  const newRows = [];
  for (const noId of [false, true]) {
    const raw = `From: Sender <sender@example.invalid>\r\nSubject: Cafe\u0301 mixed ${noId ? "no-id" : "parent"}\r\n${noId ? "" : `Message-ID: <mixed-${r.key}@example.invalid>\r\n`}Content-Type: text/plain; charset=utf-8\r\n\r\nExact new-format body.\r\n`;
    const id = await importRaw(engine, r.actor, session, r.source.id, r.source.inbox, raw);
    await writePrivate(`${file}.mixed.${noId ? "no-id" : "parent"}.json`, { id });
    const summary = await engine.mail.getMessageSummaries(r.actor, session, r.source.id, [id]);
    const parent = summary.list[0];
    assert(parent);
    const reply = await engine.mail.prepareReply(r.actor, session, r.source.id, id);
    assert.deepEqual(reply.replyContext, { parentEmailId: id });
    if (noId) {
      assert.deepEqual(reply.inReplyTo, []);
      assert.deepEqual(reply.references, []);
    }
    const payload = makeDraft(r, {
      subject: reply.subject,
      inReplyTo: reply.inReplyTo,
      references: reply.references,
      replyContext: reply.replyContext,
    });
    await writePrivate(`${file}.mixed.${noId ? "no-id" : "parent"}.intent.json`, payload);
    const draft = await engine.mail.saveDraft(r.actor, session, r.source.id, payload);
    await writePrivate(`${file}.mixed.${noId ? "no-id" : "parent"}.draft.json`, draft);
    const drafted = (
      await engine.mail.getMessageSummaries(r.actor, session, r.source.id, [draft.id])
    ).list[0];
    assert(drafted);
    assert.equal(drafted.threadId, parent.threadId);
    const reloaded = await engine.mail.getDraftReplyContext(
      r.actor,
      session,
      r.source.id,
      draft.id,
    );
    assert.deepEqual(reloaded.list[0]?.replyContext, { parentEmailId: id });
    newRows.push(
      { id, label: noId ? "new-no-id-parent" : "new-parent" },
      { id: draft.id, label: noId ? "new-no-id-child" : "new-child" },
    );
  }
  const child = newRows.find((row) => row.label === "new-child");
  assert(child);
  const copiedContext = await engine.mail.copyMessages(r.actor, session, {
    mutationId: randomUUID(),
    fromAccountId: r.source.id,
    accountId: r.target.id,
    create: { context: { id: child.id, mailboxIds: { [r.target.inbox]: true } } },
  });
  const copiedId = copiedContext.copy.created?.context?.id;
  assert(copiedId);
  await writePrivate(`${file}.mixed.context-copy.json`, { id: copiedId, result: copiedContext });
  assert.equal(
    (await engine.mail.getDraftReplyContext(r.actor, session, r.target.id, copiedId)).list[0]
      ?.replyContext,
    null,
  );
  const newSource = await capture(engine, r.actor, session, r.source.id, newRows);
  for (const row of newSource)
    assert.deepEqual(row.before, row.canonical, "New raw/draft writes must already be canonical");
  const newTarget = await capture(engine, r.actor, session, r.target.id, [
    { id: legacyId, label: "mixed-legacy-copy" },
    { id: copiedId, label: "mixed-canonical-copy" },
  ]);
  assert.deepEqual(newTarget[0]?.before, original.before);
  assert.deepEqual(newTarget[1]?.before, newTarget[1]?.canonical);
  const source = { ...r.source, rows: [...r.source.rows, ...newSource] },
    target = { ...r.target, rows: [...r.target.rows, ...newTarget] };
  const output = mixedSchema.parse({
    version: 1,
    policy,
    tenant: r.tenant,
    source,
    target,
    expectedEligible: { source: r.source.rows.length, target: r.target.rows.length + 1 },
    sourceBeforeApply: await immutableAccount(engine, r.actor, session, source),
    targetBeforeApply: await immutableAccount(engine, r.actor, session, target),
  });
  await writePrivate(`${file}.mixed.json`, output);
}

const applyReceipt = z.object({
  policy: z.literal(policy),
  mode: z.literal("apply"),
  scope: z.object({
    application: z.literal("kurriermail"),
    tenantId: z.uuid(),
    accountId: z.uuid(),
  }),
  committedRows: z.number().int().nonnegative(),
  remainingRows: z.number().int().nonnegative(),
  commitUncertain: z.literal(false),
  outcome: z.enum(["more", "complete"]),
  errorCode: z.null(),
});
async function verify(engine: EngineClient, file: string, r: Receipt, m: Mixed) {
  await assert.rejects(lstat(`${file}.verify.reservation.json`), { code: "ENOENT" });
  assert.equal(m.tenant, r.tenant);
  for (const [name, account] of [
    ["source", m.source],
    ["target", m.target],
  ] as const) {
    assert.equal(account.id, r[name].id);
    const receipts = z
      .array(applyReceipt)
      .min(1)
      .max(100)
      .parse(await privateJson(`${file}.${name}.apply.json`));
    for (const result of receipts) {
      assert.equal(result.scope.tenantId, r.tenant);
      assert.equal(result.scope.accountId, account.id);
    }
    assert.equal(
      receipts.reduce((sum, row) => sum + row.committedRows, 0),
      m.expectedEligible[name],
    );
    assert.equal(receipts.at(-1)?.remainingRows, 0);
    assert.equal(receipts.at(-1)?.outcome, "complete");
  }
  const session = await engine.mail.session(r.actor);
  assert(contextFeature(session));
  await writePrivate(`${file}.verify.reservation.json`, {
    policy,
    tenant: r.tenant,
    phase: "verify",
  });
  try {
    for (const [name, account] of [
      ["source", m.source],
      ["target", m.target],
    ] as const) {
      const current = await capture(engine, r.actor, session, account.id, account.rows);
      for (const row of current) {
        const before = account.rows.find((value) => value.id === row.id);
        assert(before);
        assert.deepEqual(row.before, before.canonical);
        assert.deepEqual(row.canonical, before.canonical);
        assert.deepEqual(row.stable, before.stable);
        assert.deepEqual(row.raw, before.raw);
        assert.deepEqual(row.body, before.body);
        if (!row.label.includes("broken")) {
          const full = (await engine.mail.getMessages(r.actor, session, account.id, [row.id]))
            .list[0];
          assert(full);
          assert.deepEqual(selected(full), before.canonical);
          const parsed = await engine.mail.parseMessages(r.actor, session, account.id, [
            row.blobId,
          ]);
          const value = parsed.parsed?.[row.blobId];
          assert(value);
          assert.deepEqual(selected(value), before.canonical);
        }
      }
      const before = m[name === "source" ? "sourceBeforeApply" : "targetBeforeApply"];
      const after = z
        .object({ emailState: z.string(), threads: z.json(), mailboxes: z.json() })
        .parse(await immutableAccount(engine, r.actor, session, account));
      assert.deepEqual(after.threads, before.threads);
      assert.deepEqual(after.mailboxes, before.mailboxes);
      const changes = await engine.mail.messageChanges(
        r.actor,
        session,
        account.id,
        before.emailState,
      );
      const changedIds = account.rows
        .filter((row) => !isDeepStrictEqual(row.before, row.canonical))
        .map((row) => row.id);
      assert.deepEqual(new Set(changes.updated), new Set(changedIds));
      assert.deepEqual(changes.created, []);
      assert.deepEqual(changes.destroyed, []);
      assert.equal(changes.hasMoreChanges, false);
    }
    const before = rootRow(m.source, "date-before"),
      leap = rootRow(m.source, "date-leap"),
      offset = rootRow(m.source, "date-offset"),
      after = rootRow(m.source, "date-after");
    const dateOrder = await engine.mail.queryMessages(r.actor, session, r.source.id, {
      filter: { inMailbox: r.source.inbox, subject: "Date-order cache" },
      sort: [{ property: "sentAt", isAscending: true }],
      limit: 100,
    });
    assert.deepEqual(dateOrder.ids, [before.id, ...[leap.id, offset.id].sort(), after.id]);
    assert.deepEqual(
      json(await engine.mail.saveDraft(r.actor, session, r.source.id, r.frozenDraft)),
      r.draftResult,
    );
    assert.deepEqual(
      json(await engine.mail.copyMessages(r.actor, session, r.frozenCopy)),
      r.copyResult,
    );
    const original = rootRow(r.source, "root");
    const prepared = await engine.mail.prepareReply(r.actor, session, r.source.id, original.id);
    assert.deepEqual(prepared.replyContext, { parentEmailId: original.id });
    const payload = makeDraft(r, {
      subject: prepared.subject,
      inReplyTo: prepared.inReplyTo,
      references: prepared.references,
      replyContext: prepared.replyContext,
    });
    await writePrivate(`${file}.verify.context.intent.json`, payload);
    const created = await engine.mail.saveDraft(r.actor, session, r.source.id, payload);
    await writePrivate(`${file}.verify.context.result.json`, created);
    const result = (
      await engine.mail.getMessageSummaries(r.actor, session, r.source.id, [created.id])
    ).list[0];
    assert(result);
    assert.equal(result.threadId, original.threadId);
    const peerSession = await engine.mail.session(r.peer);
    assert.deepEqual(
      (await engine.mail.getDraftReplyContext(r.peer, peerSession, r.source.id, created.id)).list[0]
        ?.replyContext,
      { parentEmailId: original.id },
    );
    const edited = await engine.mail.saveDraft(r.actor, session, r.source.id, {
      ...payload,
      mutationId: randomUUID(),
      replaceId: created.id,
      ifInState: (await engine.mail.getMessageSummaries(r.actor, session, r.source.id, [])).state,
      subject: "A different subject",
      replyContext: undefined,
    });
    const editedRow = (
      await engine.mail.getMessageSummaries(r.actor, session, r.source.id, [edited.id])
    ).list[0];
    assert(editedRow);
    assert.notEqual(editedRow.threadId, original.threadId);
    const restored = await engine.mail.saveDraft(r.actor, session, r.source.id, {
      ...payload,
      mutationId: randomUUID(),
      replaceId: edited.id,
      ifInState: (await engine.mail.getMessageSummaries(r.actor, session, r.source.id, [])).state,
      replyContext: undefined,
    });
    assert.equal(
      (await engine.mail.getMessageSummaries(r.actor, session, r.source.id, [restored.id])).list[0]
        ?.threadId,
      original.threadId,
    );
    const legacyDraft = rootRow(r.source, "legacy-draft");
    const draftSubject = z.string().parse(legacyDraft.canonical.subject);
    const replacement = await engine.mail.saveDraft(
      r.actor,
      session,
      r.source.id,
      makeDraft(r, {
        replaceId: legacyDraft.id,
        ifInState: (await engine.mail.getMessageSummaries(r.actor, session, r.source.id, [])).state,
        subject: draftSubject,
        body: "Edited body.",
      }),
    );
    const replaced = (
      await engine.mail.getMessageSummaries(r.actor, session, r.source.id, [replacement.id])
    ).list[0];
    assert(replaced);
    assert.notEqual(replaced.id, legacyDraft.id);
    assert.equal(replaced.threadId, legacyDraft.threadId);
    assert.deepEqual(replaced.messageId, [`first-draft-${r.key}@example.invalid`]);
    const validContext = (
      await engine.mail.getDraftReplyContext(r.actor, session, r.source.id, restored.id)
    ).list[0];
    assert(validContext);
    const state = (await engine.mail.getMessageSummaries(r.actor, session, r.source.id, [])).state;
    const foreignParent = rootRow(r.target, "copied-root");
    await assert.rejects(
      engine.mail.saveDraft(r.actor, session, r.source.id, {
        ...payload,
        mutationId: randomUUID(),
        replyContext: { parentEmailId: foreignParent.id },
      }),
      (error) => error instanceof EngineError && error.code === "invalidReplyContext",
    );
    assert.equal(
      (await engine.mail.getMessageSummaries(r.actor, session, r.source.id, [])).state,
      state,
    );
    await engine.management.access.replace(
      r.tenant,
      r.source.id,
      r.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    const peerBefore = await engine.mail.getDraftReplyContext(
      r.peer,
      peerSession,
      r.source.id,
      restored.id,
    );
    await assert.rejects(
      engine.mail.getDraftReplyContext(r.actor, session, r.source.id, restored.id),
      (error) =>
        error instanceof EngineError && ["forbidden", "accountNotFound"].includes(error.code),
    );
    assert.deepEqual(
      await engine.mail.getDraftReplyContext(r.peer, peerSession, r.source.id, restored.id),
      peerBefore,
    );
    await writePrivate(`${file}.verified.json`, {
      version: 1,
      policy,
      tenant: r.tenant,
      newSends: 0,
      originalRows: { source: r.source.rows.length, target: r.target.rows.length },
      mixedRows: { source: m.source.rows.length, target: m.target.rows.length },
    });
  } finally {
    await engine.management.tenants.upsert(
      r.key,
      { displayName: label, active: false },
      randomUUID(),
    );
  }
}

// API-only phases; never starts/migrates an engine, applies a policy or submits mail.
test("canonical header reconstruction preserves bytes/history and supports current local reply context", async () => {
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname,
    "/kurriermail_product_test",
  );
  const phase = z
    .enum(["prepare", "mixed", "verify"])
    .parse(process.env.KURRIER_CANONICAL_TEST_PHASE);
  const file = z.string().min(1).parse(process.env.KURRIER_CANONICAL_TEST_RECEIPT_FILE);
  assert(path.isAbsolute(file));
  const origin = new URL(z.url().parse(process.env.KURRIER_ENGINE_URL));
  assert(["127.0.0.1", "localhost"].includes(origin.hostname) && origin.pathname === "/");
  const engine = await engineClient();
  if (phase === "prepare") return prepare(engine, origin.origin, file);
  const receipt = receiptSchema.parse(await privateJson(file));
  assert.equal(receipt.engineOrigin, origin.origin);
  assert.equal(receipt.actor.tenantId, receipt.tenant);
  assert.equal(receipt.peer.tenantId, receipt.tenant);
  assert.equal(receipt.frozenDraft.identityId, receipt.identity);
  assert.equal(receipt.frozenDraft.from.email, receipt.address);
  assert.equal(receipt.frozenDraft.draftsId, receipt.source.drafts);
  assert.equal(receipt.frozenCopy.fromAccountId, receipt.source.id);
  assert.equal(receipt.frozenCopy.accountId, receipt.target.id);
  if (phase === "mixed") return mixed(engine, file, receipt);
  return verify(engine, file, receipt, mixedSchema.parse(await privateJson(`${file}.mixed.json`)));
});
