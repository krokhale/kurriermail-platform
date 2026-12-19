import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { lstat, open, readFile } from "node:fs/promises";
import path from "node:path";
import test from "node:test";
import {
  type Actor,
  type CopyInput,
  type DraftInput,
  type EmailBodyPart,
  type EngineClient,
  EngineError,
  type JmapSession,
} from "@kurrier/engine";
import { z } from "zod";
import { engineClient } from "../lib/helpers/engine/client";

const policy = "omit-body-cache-v1";
const label = "Synthetic body-cache qualification";
const accountSchema = z.object({
  id: z.uuid(),
  inbox: z.uuid(),
  ids: z.array(z.uuid()).min(1).max(10),
  readableIds: z.array(z.uuid()).min(1).max(10),
  brokenId: z.uuid(),
  replyId: z.uuid(),
});
const receiptSchema = z.object({
  version: z.literal(1),
  policy: z.literal(policy),
  engineOrigin: z.url(),
  key: z.uuid(),
  tenant: z.uuid(),
  principal: z.uuid(),
  actor: z.object({ tenantId: z.uuid(), authIssuer: z.url(), authSubject: z.string() }),
  source: accountSchema,
  target: accountSchema,
  identity: z.uuid(),
  address: z.email(),
  drafts: z.uuid(),
  draftMutation: z.uuid(),
  copyMutation: z.uuid(),
  draftResult: z.json(),
  copyResult: z.json(),
  baseline: z.json(),
});
type Receipt = z.infer<typeof receiptSchema>;
type Account = z.infer<typeof accountSchema>;

async function privateJson(file: string) {
  assert(path.isAbsolute(file));
  const stat = await lstat(file);
  assert(stat.isFile() && !stat.isSymbolicLink() && stat.size <= 2 * 1024 * 1024);
  assert.equal(stat.mode & 0o077, 0);
  assert.equal(stat.uid, process.getuid?.());
  return JSON.parse(await readFile(file, "utf8")) as unknown;
}
async function writePrivate(file: string, value: unknown) {
  assert(path.isAbsolute(file));
  const directory = await lstat(path.dirname(file));
  assert(directory.isDirectory() && !directory.isSymbolicLink());
  assert.equal(directory.mode & 0o077, 0);
  assert.equal(directory.uid, process.getuid?.());
  const handle = await open(file, "wx", 0o600);
  try {
    await handle.writeFile(`${JSON.stringify(value)}\n`);
  } finally {
    await handle.close();
  }
}
function json(value: unknown) {
  return z.json().parse(JSON.parse(JSON.stringify(value)));
}
function digest(bytes: Buffer) {
  return { size: bytes.length, sha256: createHash("sha256").update(bytes).digest("hex") };
}
function draftIntent(
  r: Pick<Receipt, "identity" | "address" | "drafts" | "draftMutation" | "key">,
): DraftInput {
  return {
    identityId: r.identity,
    from: { email: r.address, name: label },
    to: [{ email: "receiver@example.invalid" }],
    subject: `Re: Cache qualification ${r.key}`,
    body: "An immutable synthetic draft.\nCafé and another line.",
    inReplyTo: [`root-${r.key}@example.invalid`],
    references: [`root-${r.key}@example.invalid`],
    mutationId: r.draftMutation,
    draftsId: r.drafts,
  };
}
function copyIntent(
  r: Pick<Receipt, "source" | "copyMutation"> & { target: Pick<Account, "id" | "inbox"> },
): CopyInput {
  return {
    fromAccountId: r.source.id,
    accountId: r.target.id,
    mutationId: r.copyMutation,
    create: {
      root: { id: r.source.replyId, mailboxIds: { [r.target.inbox]: true } },
      broken: { id: r.source.brokenId, mailboxIds: { [r.target.inbox]: true } },
    },
  };
}
async function snapshot(
  engine: EngineClient,
  actor: Actor,
  session: JmapSession,
  accounts: Account[],
) {
  const snapshots = [];
  for (const account of accounts) {
    const summaries = await engine.mail.getMessageSummaries(
      actor,
      session,
      account.id,
      account.ids,
    );
    assert.equal(summaries.list.length, account.ids.length);
    const threads = await engine.mail.getThreads(actor, session, account.id, [
      ...new Set(summaries.list.map((email) => email.threadId)),
    ]);
    const raw = [];
    for (const email of summaries.list) {
      const response = await engine.mail.download(actor, session, account.id, email.blobId);
      raw.push({ id: email.id, ...digest(Buffer.from(await response.arrayBuffer())) });
    }
    const structures = [],
      parts: ({ blobId: string } & ReturnType<typeof digest>)[] = [],
      nested: Awaited<ReturnType<EngineClient["mail"]["parseMessages"]>>[] = [];
    async function inspect(part: EmailBodyPart) {
      if (part.blobId) {
        const bytes = Buffer.from(
          await (
            await engine.mail.downloadPart(actor, session, account.id, part.blobId, {
              name: "synthetic.bin",
              type: part.type,
            })
          ).arrayBuffer(),
        );
        parts.push({ blobId: part.blobId, ...digest(bytes) });
        if (part.type === "message/rfc822") {
          const parsed = await engine.mail.parseMessages(
            actor,
            session,
            account.id,
            [part.blobId],
            {
              fetchAllBodyValues: true,
            },
          );
          nested.push(parsed);
          const inner = parsed.parsed?.[part.blobId];
          assert(inner);
          // This fixture has one explicit nested boundary, with no message recursion.
          assert.notEqual(inner.bodyStructure.type, "message/rfc822");
          await inspect(inner.bodyStructure);
        }
      }
      for (const child of part.subParts ?? []) await inspect(child);
    }
    for (const id of account.readableIds) {
      const structure = await engine.mail.getMessageStructure(actor, session, account.id, id, true);
      const root = structure.list[0]?.bodyStructure;
      assert(root);
      structures.push(structure);
      await inspect(root);
    }
    let invalidBodyCode = "";
    await assert.rejects(
      engine.mail.getMessages(actor, session, account.id, [account.brokenId]),
      (error) => {
        assert(error instanceof EngineError);
        invalidBodyCode = error.code;
        return error.code === "invalidData";
      },
    );
    snapshots.push({
      accountId: account.id,
      summaries,
      threads,
      raw,
      structures,
      parts,
      nested,
      invalidBodyCode,
      defaults: await engine.mail.getMessages(actor, session, account.id, account.readableIds),
      bodies: await engine.mail.getMessages(actor, session, account.id, account.readableIds, {
        fetchAllBodyValues: true,
      }),
      headers: await engine.mail.getMessageHeaders(
        actor,
        session,
        account.id,
        account.ids,
        [
          { name: "Subject", form: "Text" },
          { name: "Message-ID", form: "MessageIds" },
          { name: "References", form: "MessageIds", all: true },
        ],
        { includeRaw: true },
      ),
      parsed: await engine.mail.parseMessages(
        actor,
        session,
        account.id,
        summaries.list.map((email) => email.blobId),
        {
          fetchAllBodyValues: true,
        },
      ),
      reply: await engine.mail.prepareReply(actor, session, account.id, account.replyId, true),
      mailboxes: await engine.mail.getMailboxes(actor, session, account.id),
      query: await engine.mail.queryMessages(actor, session, account.id, { calculateTotal: true }),
      filtered: await engine.mail.queryMessages(actor, session, account.id, {
        filter: { hasAttachment: true },
        calculateTotal: true,
      }),
      collapsed: await engine.mail.queryMessages(actor, session, account.id, {
        collapseThreads: true,
        calculateTotal: true,
      }),
      changes: await engine.mail.messageChanges(actor, session, account.id, summaries.state),
      threadChanges: await engine.mail.threadChanges(actor, session, account.id, threads.state),
    });
  }
  return json(snapshots);
}

// Two explicit phases: seed/freeze before upgrade, then compare after operator-scoped
// compaction. No submission, direct engine DB access, migration or automatic apply.
test("SDK reads and immutable intents survive scoped body-cache omission", async () => {
  assert.equal(
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname,
    "/kurriermail_product_test",
  );
  const phase = z.enum(["prepare", "verify"]).parse(process.env.KURRIER_CACHE_TEST_PHASE);
  const file = z.string().min(1).parse(process.env.KURRIER_CACHE_TEST_RECEIPT_FILE);
  assert(path.isAbsolute(file));
  const origin = new URL(z.url().parse(process.env.KURRIER_ENGINE_URL));
  assert(["127.0.0.1", "localhost"].includes(origin.hostname));
  assert.equal(origin.pathname, "/");
  const engine = await engineClient();
  if (phase === "prepare") {
    const directory = await lstat(path.dirname(file));
    assert(directory.isDirectory() && !directory.isSymbolicLink());
    assert.equal(directory.mode & 0o077, 0);
    assert.equal(directory.uid, process.getuid?.());
    // Refuse an accidental repeat before any API write, not only at receipt creation.
    for (const suffix of ["", ".source.scope.json", ".target.scope.json"])
      await assert.rejects(lstat(`${file}${suffix}`), { code: "ENOENT" });
    const key = randomUUID();
    const tenant = (
      await engine.management.tenants.upsert(
        key,
        { displayName: label, active: true },
        randomUUID(),
      )
    ).resource.id;
    const issuer = z.url().parse(process.env.KURRIER_AUTH_ISSUER);
    const subject = `cache-${key}`;
    const principal = (
      await engine.management.principals.upsert(
        subject,
        {
          authIssuer: issuer,
          authSubject: subject,
          active: true,
        },
        randomUUID(),
      )
    ).resource.id;
    await engine.management.members.set(tenant, principal, true, randomUUID());
    const actor = { tenantId: tenant, authIssuer: issuer, authSubject: subject };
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
        principal,
        { read: true, modify: true, sendAsAddressIds: [] },
        randomUUID(),
      );
      accounts.push(id);
    }
    const sourceId = accounts[0],
      targetId = accounts[1];
    assert(sourceId && targetId);
    const address = `cache-${key}@example.invalid`;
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
      principal,
      { read: true, modify: true, sendAsAddressIds: [identity] },
      randomUUID(),
    );
    const session = await engine.mail.session(actor);
    const sourceFolders = (await engine.mail.getMailboxes(actor, session, sourceId)).list;
    const sourceInbox = sourceFolders.find((folder) => folder.role === "inbox")?.id;
    const drafts = sourceFolders.find((folder) => folder.role === "drafts")?.id;
    const targetInbox = (await engine.mail.getMailboxes(actor, session, targetId)).list.find(
      (folder) => folder.role === "inbox",
    )?.id;
    assert(sourceInbox && drafts && targetInbox);
    const raw = Buffer.from(
      [
        "From: Synthetic <sender@example.invalid>",
        "To: receiver@example.invalid",
        `Subject: Cache qualification ${key}`,
        `Message-ID: <root-${key}@example.invalid>`,
        'Content-Type: multipart/mixed; boundary="cache"',
        "",
        "--cache",
        "Content-Type: text/plain; charset=utf-8",
        "",
        "Café and exact body bytes.",
        "--cache",
        "Content-Type: application/octet-stream",
        "Content-Transfer-Encoding: base64",
        'Content-Disposition: attachment; filename="cache.bin"',
        "",
        "AAEC/w==",
        "--cache",
        "Content-Type: message/rfc822",
        "",
        "From: inner@example.invalid",
        "Subject: Inner cache",
        "Content-Type: text/plain",
        "",
        "Nested body.",
        "--cache--",
        "",
      ].join("\r\n"),
    );
    const reply = Buffer.from(
      `From: receiver@example.invalid\r\nSubject: Re: Cache qualification ${key}\r\nMessage-ID: <reply-${key}@example.invalid>\r\nReferences: <root-${key}@example.invalid>\r\n\r\nA reply.`,
    );
    const large = Buffer.from(
      `Subject: Large cache\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n${"Large synthetic café line.\r\n".repeat(4000)}`,
    );
    const malformed = Buffer.from(
      "Subject: Malformed cache\r\nContent-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n=GG",
    );
    const ids = [];
    for (const bytes of [raw, reply, large, malformed]) {
      const uploaded = await engine.mail.upload(actor, session, sourceId, bytes);
      const result = await engine.mail.importMessages(actor, session, sourceId, {
        seed: {
          blobId: uploaded.blobId,
          mailboxIds: { [sourceInbox]: true },
          keywords: { $flagged: true },
        },
      });
      const created = result.created?.seed;
      assert(created);
      ids.push(created.id);
    }
    const rootId = ids[0],
      brokenId = ids[3];
    assert(rootId && brokenId);
    const source = accountSchema.parse({
      id: sourceId,
      inbox: sourceInbox,
      ids,
      readableIds: ids.slice(0, 3),
      brokenId,
      replyId: rootId,
    });
    const context = {
      key,
      tenant,
      principal,
      actor,
      identity,
      address,
      drafts,
      source,
      draftMutation: randomUUID(),
      copyMutation: randomUUID(),
    };
    const draftResult = await engine.mail.saveDraft(actor, session, sourceId, draftIntent(context));
    source.ids.push(draftResult.id);
    source.readableIds.push(draftResult.id);
    const targetSeed = { id: targetId, inbox: targetInbox };
    const copyResult = await engine.mail.copyMessages(
      actor,
      session,
      copyIntent({ ...context, target: targetSeed }),
    );
    const copiedRoot = copyResult.copy.created?.root?.id,
      copiedBroken = copyResult.copy.created?.broken?.id;
    assert(copiedRoot && copiedBroken);
    const target = accountSchema.parse({
      ...targetSeed,
      ids: [copiedRoot, copiedBroken],
      readableIds: [copiedRoot],
      brokenId: copiedBroken,
      replyId: copiedRoot,
    });
    const receipt = receiptSchema.parse({
      ...context,
      target,
      version: 1,
      policy,
      engineOrigin: origin.origin,
      draftResult: json(draftResult),
      copyResult: json(copyResult),
      baseline: await snapshot(engine, actor, session, [source, target]),
    });
    await writePrivate(file, receipt);
    for (const [name, account] of [
      ["source", source],
      ["target", target],
    ] as const)
      await writePrivate(`${file}.${name}.scope.json`, {
        application: "kurriermail",
        tenantId: tenant,
        accountId: account.id,
      });
  } else {
    const receipt = receiptSchema.parse(await privateJson(file));
    assert.equal(receipt.engineOrigin, origin.origin);
    assert.equal(receipt.actor.tenantId, receipt.tenant);
    const session = await engine.mail.session(receipt.actor);
    for (const [name, account] of [
      ["source", receipt.source],
      ["target", receipt.target],
    ] as const) {
      const result = z
        .object({
          policy: z.literal(policy),
          mode: z.literal("apply"),
          scope: z.object({
            application: z.literal("kurriermail"),
            tenantId: z.uuid(),
            accountId: z.uuid(),
          }),
          rowsCompactedThisCall: z.number().int().positive(),
          jsonbValueBytesBefore: z.number().int().positive(),
          jsonbValueBytesAfter: z.number().int().nonnegative(),
          eligibleRowsRemaining: z.literal(0),
          outcome: z.literal("complete"),
        })
        .parse(await privateJson(`${file}.${name}.apply.json`));
      assert.equal(result.scope.tenantId, receipt.tenant);
      assert.equal(result.scope.accountId, account.id);
      assert.equal(result.rowsCompactedThisCall, account.ids.length);
      assert(result.jsonbValueBytesAfter < result.jsonbValueBytesBefore);
    }
    assert.deepEqual(
      await snapshot(engine, receipt.actor, session, [receipt.source, receipt.target]),
      receipt.baseline,
    );
    assert.deepEqual(
      json(
        await engine.mail.saveDraft(
          receipt.actor,
          session,
          receipt.source.id,
          draftIntent(receipt),
        ),
      ),
      receipt.draftResult,
    );
    assert.deepEqual(
      json(await engine.mail.copyMessages(receipt.actor, session, copyIntent(receipt))),
      receipt.copyResult,
    );
    const replacement = await engine.mail.saveDraft(receipt.actor, session, receipt.source.id, {
      ...draftIntent(receipt),
      mutationId: randomUUID(),
      replaceId: z.object({ id: z.uuid() }).parse(receipt.draftResult).id,
      ifInState: (
        await engine.mail.getMessageSummaries(receipt.actor, session, receipt.source.id, [])
      ).state,
      body: "Replacement after omission. Café.",
    });
    const read = await engine.mail.getMessages(
      receipt.actor,
      session,
      receipt.source.id,
      [replacement.id],
      { fetchAllBodyValues: true },
    );
    assert(
      Object.values(read.list[0]?.bodyValues ?? {}).some((value) =>
        value.value.includes("Replacement after omission. Café."),
      ),
    );
    const freshBody = "Imported after omission. Café.";
    const upload = await engine.mail.upload(
      receipt.actor,
      session,
      receipt.source.id,
      Buffer.from(
        `Subject: New compact metadata\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n${freshBody}`,
      ),
    );
    const imported = await engine.mail.importMessages(receipt.actor, session, receipt.source.id, {
      fresh: { blobId: upload.blobId, mailboxIds: { [receipt.source.inbox]: true } },
    });
    const fresh = imported.created?.fresh;
    assert(fresh);
    const copied = await engine.mail.copyMessages(receipt.actor, session, {
      fromAccountId: receipt.source.id,
      accountId: receipt.target.id,
      mutationId: randomUUID(),
      create: { fresh: { id: fresh.id, mailboxIds: { [receipt.target.inbox]: true } } },
    });
    const copiedId = copied.copy.created?.fresh?.id;
    assert(copiedId);
    for (const [account, id] of [
      [receipt.source.id, fresh.id],
      [receipt.target.id, copiedId],
    ] as const) {
      const result = await engine.mail.getMessages(receipt.actor, session, account, [id], {
        fetchAllBodyValues: true,
      });
      assert(
        Object.values(result.list[0]?.bodyValues ?? {}).some((value) => value.value === freshBody),
      );
    }
    await engine.management.access.replace(
      receipt.tenant,
      receipt.source.id,
      receipt.principal,
      { read: false, modify: false, sendAsAddressIds: [] },
      randomUUID(),
    );
    await assert.rejects(
      engine.mail.getMessages(receipt.actor, session, receipt.source.id, [replacement.id]),
      (error) =>
        error instanceof EngineError && ["forbidden", "accountNotFound"].includes(error.code),
    );
    await engine.management.tenants.upsert(
      receipt.key,
      { displayName: label, active: false },
      randomUUID(),
    );
  }
});
