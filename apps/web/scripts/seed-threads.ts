import { readFile, writeFile } from "node:fs/promises";
import { users } from "@kurrier/db/schema";
import { workspaceMembers, workspaces } from "@kurrier/workspaces";
import { and, eq } from "drizzle-orm";
import { closeProductDatabase, productDatabase } from "../lib/helpers/database";
import { engineClient } from "../lib/helpers/engine/client";

const path = new URL("../../../local/seeded-threads.json", import.meta.url);
try {
  if (
    new URL(process.env.KURRIER_PRODUCT_DATABASE_URL ?? "").pathname !== "/kurriermail_product_dev"
  )
    throw Error("Synthetic development database required");
  const [owner] = await productDatabase()
    .select({ workspace: workspaces, user: users })
    .from(workspaces)
    .innerJoin(workspaceMembers, eq(workspaceMembers.workspaceId, workspaces.id))
    .innerJoin(users, eq(users.id, workspaceMembers.userId))
    .where(
      and(
        eq(workspaces.name, "Acme Development"),
        eq(workspaceMembers.role, "owner"),
        eq(workspaceMembers.active, true),
      ),
    )
    .limit(1);
  if (
    !owner?.workspace.engineTenantId ||
    !/^alice\.dev\.[0-9]+@example\.invalid$/.test(owner.user.email) ||
    owner.workspace.subscription !== "active"
  )
    throw Error("Named synthetic workspace owner required");
  const engine = await engineClient();
  const actor = {
    tenantId: owner.workspace.engineTenantId,
    authIssuer: owner.user.authIssuer,
    authSubject: owner.user.authSubject,
  };
  const session = await engine.mail.session(actor);
  const support = Object.entries(session.accounts).find(
    ([, account]) => account.name === "Support",
  );
  if (!support) throw Error("Explicit Support account access required");
  const accountId = support[0];
  const addresses = await engine.management.addresses.list(actor.tenantId);
  const suffix = owner.workspace.id.slice(0, 8);
  const from = `alice@acme-${suffix}.example.invalid`,
    to = `support@acme-${suffix}.example.invalid`;
  if (
    ![from, to].every((email) =>
      addresses.list.some((address) => address.email === email && address.active === true),
    )
  )
    throw Error("Synthetic active addresses required");
  const inbox = (await engine.mail.getMailboxes(actor, session, accountId)).list.find(
    (folder) => folder.role === "inbox",
  );
  if (!inbox) throw Error("Inbox required");
  let manifest: Record<string, string> = {};
  try {
    manifest = JSON.parse(await readFile(path, "utf8"));
  } catch (error) {
    if (!(error && typeof error === "object" && "code" in error && error.code === "ENOENT"))
      throw error;
  }
  if (manifest.accountId && manifest.accountId !== accountId)
    throw Error("Existing conversation fixture belongs to another account");
  manifest.accountId = accountId;
  const parent = `launch-root.${owner.workspace.id}@fixture.example.invalid`;
  for (const kind of ["child", "root"] as const) {
    if (manifest[kind]) {
      if (!(await engine.mail.getMessages(actor, session, accountId, [manifest[kind]])).list.length)
        throw Error("Existing fixture was removed; inspect before reseeding");
      continue;
    }
    const date = new Date(Date.now() - (kind === "child" ? 60 : 300) * 1000);
    const raw = Buffer.from(
      [
        `From: Alice Example <${from}>`,
        `Reply-To: Alice Example <${from}>`,
        `To: Support <${to}>`,
        "Cc: Observer <observer@fixture.example.invalid>",
        "Bcc: hidden@fixture.example.invalid",
        `Subject: ${kind === "child" ? "Re: " : ""}Project launch — conversation check`,
        `Message-ID: <${kind === "root" ? parent : `launch-child.${owner.workspace.id}@fixture.example.invalid`}>`,
        ...(kind === "child" ? [`In-Reply-To: <${parent}>`, `References: <${parent}>`] : []),
        `Date: ${date.toUTCString()}`,
        "MIME-Version: 1.0",
        "Content-Type: text/plain; charset=utf-8",
        "Content-Transfer-Encoding: 8bit",
        "",
        kind === "root"
          ? "Hi Support,\r\n\r\nCan we confirm the launch handoff? This synthetic message starts our conversation.\r\n\r\nAlice"
          : "Hi Support,\r\n\r\nThe checklist is ready. Reply here to keep the launch discussion together.\r\n\r\nAlice",
        "",
      ].join("\r\n"),
    );
    const upload = await engine.mail.upload(actor, session, accountId, raw);
    const imported = await engine.mail.importMessages(actor, session, accountId, {
      sample: {
        blobId: upload.blobId,
        mailboxIds: { [inbox.id]: true },
        receivedAt: date.toISOString(),
      },
    });
    if (!imported.created?.sample) throw Error("Synthetic conversation import rejected");
    manifest[kind] = imported.created.sample.id;
    manifest.threadId = imported.created.sample.threadId;
    await writeFile(path, JSON.stringify(manifest), { mode: 0o600 });
  }
  const messages = await engine.mail.getMessages(actor, session, accountId, [
    manifest.root!,
    manifest.child!,
  ]);
  if (new Set(messages.list.map((message) => message.threadId)).size !== 1)
    throw Error("Conversation grouping did not match");
  console.log(
    "Two synthetic conversation messages are ready in Support. No grants, credentials or external mail were changed.",
  );
} finally {
  await closeProductDatabase();
}
