import { readFile, writeFile } from "node:fs/promises";
import { users } from "@kurrier/db/schema";
import { workspaceMembers, workspaces } from "@kurrier/workspaces";
import { and, eq } from "drizzle-orm";
import { z } from "zod";
import { closeProductDatabase, productDatabase } from "../lib/helpers/database";
import { engineClient } from "../lib/helpers/engine/client";
import { listMailboxes, method } from "../lib/helpers/mail/data";

const db = productDatabase();
const [record] = await db
  .select({ workspace: workspaces, user: users })
  .from(workspaces)
  .innerJoin(workspaceMembers, eq(workspaceMembers.workspaceId, workspaces.id))
  .innerJoin(users, eq(users.id, workspaceMembers.userId))
  .where(and(eq(workspaces.name, "Acme Development"), eq(workspaceMembers.role, "owner")))
  .limit(1);
if (
  !record?.user.email.startsWith("alice.dev.") ||
  !record.user.email.endsWith("@example.invalid") ||
  !record.workspace.engineTenantId
)
  throw Error("Synthetic development workspace is not ready");
const engine = await engineClient();
const actor = {
  authIssuer: record.user.authIssuer,
  authSubject: record.user.authSubject,
  tenantId: record.workspace.engineTenantId,
};
const session = await engine.mail.session(actor);
const manifestPath = new URL("../../../local/seeded-mail.json", import.meta.url);
let manifest: Record<string, string> = {};
try {
  manifest = JSON.parse(await readFile(manifestPath, "utf8"));
} catch (error) {
  if (!(error && typeof error === "object" && "code" in error && error.code === "ENOENT"))
    throw error;
}
const examples = [
  {
    key: "welcome",
    from: "Maya Chen <maya@team.example.invalid>",
    subject: "Welcome to your new workspace",
    text: "Hi Alice,\n\nWelcome to Acme. Your personal mailbox and the shared Support inbox are ready for a look around.\n\nStart with the messages on the left, switch folders, and open Support from the account selector above. Everyone assigned to that account sees the same messages and state.\n\nSee you at the team catch-up,\nMaya",
    seen: false,
    role: "inbox",
  },
  {
    key: "launch",
    from: "Jordan Lee <jordan@team.example.invalid>",
    subject: "Friday launch checklist",
    text: "Hi team,\n\nA quick update before Friday:\n\n• Final review of the welcome email\n• Confirm the support handoff\n• Share the launch notes with everyone\n\nPlease send any final copy changes before the afternoon review.\n\nThanks,\nJordan",
    seen: false,
    role: "inbox",
  },
  {
    key: "design",
    from: "Priya Shah <priya@design.example.invalid>",
    subject: "A calmer place for your conversations",
    text: "Hi Alice,\n\nI have been reviewing the new mail layout. The continuous panes, quiet dividers and compact message rows make it much easier to scan a busy inbox.\n\nThe latest notes are ready for our next design session.\n\nPriya",
    seen: true,
    role: "inbox",
  },
  {
    key: "handoff",
    from: "Sam Rivera <sam@support.example.invalid>",
    subject: "Shared inbox handoff for tomorrow",
    text: "Hello team,\n\nThere are three open conversations for tomorrow. I have left the background notes in each thread so the next person can pick things up.\n\nThis is the shared Support account: reading or organizing a message updates the same mailbox for everyone with access.\n\nThanks,\nSam",
    seen: false,
    role: "inbox",
  },
  {
    key: "review",
    from: "Alex Kim <alex@team.example.invalid>",
    subject: "Re: Team catch-up",
    text: "Thursday at 10 works well for me.\n\nLet's keep the first part focused on the launch, then leave time for questions.\n\nAlex",
    seen: true,
    role: "inbox",
  },
  {
    key: "sent",
    from: "Alice Example <alice@team.example.invalid>",
    subject: "Notes from our planning session",
    text: "Hi everyone,\n\nHere are the notes from today's planning session. We will start with a small, complete workflow and build on it together.\n\nAlice\n\n[Locally imported demonstration message; no external delivery occurred.]",
    seen: true,
    role: "sent",
  },
];
let imported = 0;
try {
  for (const [accountId, account] of Object.entries(session.accounts)) {
    if (!["Alice", "Support"].includes(account.name)) continue;
    const folders = await listMailboxes(engine, actor, session, accountId);
    for (const [index, sample] of examples.entries()) {
      const marker = `${accountId}:${sample.key}`;
      if (manifest[marker]) continue;
      const folder = folders.find((folder) => folder.role === sample.role);
      if (!folder) throw Error("Required demonstration folder missing");
      const date = new Date(
        Date.now() - (index * 3 + (account.name === "Support" ? 1 : 0)) * 3600_000,
      );
      const mime = Buffer.from(
        [
          `From: ${sample.from}`,
          `To: ${account.name} <${account.name.toLowerCase()}@example.invalid>`,
          `Subject: ${sample.subject}`,
          `Date: ${date.toUTCString()}`,
          `Message-ID: <${sample.key}.${accountId}@fixture.example.invalid>`,
          "MIME-Version: 1.0",
          "Content-Type: text/plain; charset=utf-8",
          "Content-Transfer-Encoding: 8bit",
          "",
          sample.text.replaceAll("\n", "\r\n"),
          "",
        ].join("\r\n"),
        "utf8",
      );
      const upload = await engine.mail.upload(actor, session, accountId, mime);
      const result = await method(engine, actor, session, "Email/import", {
        accountId,
        emails: {
          sample: {
            blobId: upload.blobId,
            mailboxIds: { [folder.id]: true },
            keywords: sample.seen ? { $seen: true } : {},
            receivedAt: date.toISOString(),
          },
        },
      });
      const parsed = z
        .object({ created: z.object({ sample: z.object({ id: z.string() }) }) })
        .parse(result);
      manifest[marker] = parsed.created.sample.id;
      imported++;
      await writeFile(manifestPath, JSON.stringify(manifest), { mode: 0o600 });
    }
  }
  console.log(
    `Imported ${imported} synthetic messages through real delegated upload/Email-import. No SMTP/SES sending occurred.`,
  );
} finally {
  await closeProductDatabase();
}
