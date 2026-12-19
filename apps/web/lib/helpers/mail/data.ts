import "server-only";
import { type Actor, type EngineClient, EngineError, type JmapSession } from "@kurrier/engine";

export type { Email, EmailSummary, Mailbox } from "@kurrier/engine";
export async function listMailboxes(
  engine: EngineClient,
  actor: Actor,
  session: JmapSession,
  accountId: string,
) {
  const value = await engine.mail.getMailboxes(actor, session, accountId);
  const order = ["inbox", "drafts", "sent", "junk", "trash"];
  return value.list.sort((a, b) => {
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
  collapseThreads = false,
) {
  const query = await engine.mail.queryMessages(actor, session, accountId, {
    filter: { inMailbox: mailboxId },
    sort: [{ property: "receivedAt", isAscending: false }],
    limit: 50,
    calculateTotal: true,
    ...(collapseThreads ? { collapseThreads: true } : {}),
  });
  const { ids } = query;
  if (!ids.length) return [];
  const value = await engine.mail.getMessageSummaries(actor, session, accountId, ids);
  // /get ordering is independent of /query; retain the engine's sorted query IDs.
  const byId = new Map(value.list.map((email) => [email.id, email]));
  return ids.flatMap((id) => {
    const email = byId.get(id);
    return email ? [email] : [];
  });
}
export async function getEmail(
  engine: EngineClient,
  actor: Actor,
  session: JmapSession,
  accountId: string,
  id: string,
) {
  const value = await engine.mail.getMessages(actor, session, accountId, [id], {
    fetchTextBodyValues: true,
    maxBodyValueBytes: 65536,
  });
  return value.list.find((email) => email.id === id) ?? null;
}

// A malformed body must not hide the mailbox list. Re-read summary rights after
// a decode/size error; never turn an authorization or storage failure into content.
export async function readSelectedEmail(
  engine: EngineClient,
  actor: Actor,
  session: JmapSession,
  accountId: string,
  id: string,
) {
  try {
    const content = await getEmail(engine, actor, session, accountId, id);
    return { selected: content, content, bodyUnavailable: false };
  } catch (error) {
    if (!(error instanceof EngineError) || !["invalidData", "tooLarge"].includes(error.code))
      throw error;
    const result = await engine.mail.getMessageSummaries(actor, session, accountId, [id]);
    const selected = result.list.find((email) => email.id === id) ?? null;
    return { selected, content: null, bodyUnavailable: selected !== null };
  }
}
