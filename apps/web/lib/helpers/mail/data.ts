import "server-only";
import type { Actor, EngineClient, JmapSession, Json } from "@kurrier/engine";
import { z } from "zod";

const address = z.object({ name: z.string().nullable().optional(), email: z.string() });
export const mailboxSchema = z.object({
  id: z.string(),
  name: z.string(),
  role: z.string().nullable(),
  unreadEmails: z.number().int(),
  totalEmails: z.number().int(),
});
export const emailSchema = z.object({
  id: z.string(),
  subject: z.string().nullable().default(null),
  from: z.array(address).nullable(),
  to: z.array(address).nullable().optional(),
  cc: z.array(address).nullable().optional(),
  bcc: z.array(address).nullable().optional(),
  hasAttachment: z.boolean().optional(),
  htmlBody: z.array(z.object({ partId: z.string() })).optional(),
  receivedAt: z.string(),
  preview: z.string(),
  keywords: z.record(z.string(), z.boolean()),
  blobId: z.string(),
  textBody: z.array(z.object({ partId: z.string() })).optional(),
  bodyValues: z
    .record(
      z.string(),
      z.object({
        value: z.string(),
        isTruncated: z.boolean().optional(),
        isEncodingProblem: z.boolean().optional(),
      }),
    )
    .optional(),
});
export type Mailbox = z.infer<typeof mailboxSchema>;
export type Email = z.infer<typeof emailSchema>;
export async function method(
  engine: EngineClient,
  actor: Actor,
  session: JmapSession,
  name: string,
  args: Record<string, Json>,
) {
  const result = await engine.mail.call(actor, session, [[name, args, "request"]]);
  const response = result.methodResponses.find((entry) => entry[2] === "request");
  if (!response || response[0] !== name) throw Error("Mail method is unavailable");
  return response[1];
}
export async function listMailboxes(
  engine: EngineClient,
  actor: Actor,
  session: JmapSession,
  accountId: string,
) {
  const value = await method(engine, actor, session, "Mailbox/get", { accountId, ids: null });
  const order = ["inbox", "drafts", "sent", "junk", "trash"];
  return z
    .object({ list: z.array(mailboxSchema) })
    .parse(value)
    .list.sort((a, b) => {
      const rank = (role: string | null) =>
        role && order.includes(role) ? order.indexOf(role) : order.length;
      return rank(a.role) - rank(b.role) || a.name.localeCompare(b.name);
    });
}
export async function listEmails(
  engine: EngineClient,
  actor: Actor,
  session: JmapSession,
  accountId: string,
  mailboxId: string,
) {
  const query = await method(engine, actor, session, "Email/query", {
    accountId,
    filter: { inMailbox: mailboxId },
    sort: [{ property: "receivedAt", isAscending: false }],
    limit: 50,
    calculateTotal: true,
  });
  const { ids } = z.object({ ids: z.array(z.string()) }).parse(query);
  if (!ids.length) return [];
  const value = await method(engine, actor, session, "Email/get", {
    accountId,
    ids,
    properties: ["id", "blobId", "subject", "from", "receivedAt", "preview", "keywords"],
  });
  return z.object({ list: z.array(emailSchema) }).parse(value).list;
}
export async function getEmail(
  engine: EngineClient,
  actor: Actor,
  session: JmapSession,
  accountId: string,
  id: string,
) {
  const value = await method(engine, actor, session, "Email/get", {
    accountId,
    ids: [id],
    fetchTextBodyValues: true,
    maxBodyValueBytes: 65536,
  });
  return z.object({ list: z.array(emailSchema) }).parse(value).list[0] ?? null;
}
