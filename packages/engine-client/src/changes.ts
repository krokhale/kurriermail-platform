import { z } from "zod";
import { type Call, canonicalUuid, createMethodCaller, type Failure, read } from "./method";
import type { Actor, JmapSession } from "./types";

// Cursors are opaque; byte bounds do not interpret or normalize their contents.
const state = z.string().refine((value) => Buffer.byteLength(value, "utf8") <= 2048);
const ids = z
  .array(canonicalUuid)
  .max(1000)
  .refine((values) => new Set(values).size === values.length);
const changes = z.object({
  accountId: canonicalUuid,
  oldState: state,
  newState: state,
  hasMoreChanges: z.boolean(),
  created: ids,
  updated: ids,
  destroyed: ids,
});
const mailboxChanges = changes.extend({
  updatedProperties: z
    .array(z.enum(["totalEmails", "unreadEmails", "totalThreads", "unreadThreads"]))
    .max(4)
    .refine((values) => new Set(values).size === values.length)
    .nullable(),
});
export type MailChanges = z.infer<typeof changes>;
export type MailboxChanges = z.infer<typeof mailboxChanges>;

export function createChangesClient(call: Call, failure: Failure) {
  const method = createMethodCaller(call, failure);
  const change = async <T extends MailChanges>(
    schema: z.ZodType<T>,
    kind: "Email" | "Mailbox" | "Thread",
    actor: Actor,
    session: JmapSession,
    accountId: string,
    sinceState: string,
    maxChanges = 1000,
  ): Promise<T> => {
    const target = canonicalUuid.parse(accountId);
    const cursor = state.parse(sinceState);
    const limit = z.number().int().min(1).max(1000).parse(maxChanges);
    const result = read(
      schema,
      await method(actor, session, `${kind}/changes`, {
        accountId: target,
        sinceState: cursor,
        maxChanges: limit,
      }),
      failure,
    );
    // Count entries, including RFC-permitted overlaps across lifecycle arrays.
    // Native typed lists are individually unique; never coalesce or reorder them.
    const entries = result.created.length + result.updated.length + result.destroyed.length;
    if (
      result.accountId !== target ||
      result.oldState !== cursor ||
      entries > limit ||
      ((result.hasMoreChanges || entries > 0) && result.newState === result.oldState)
    )
      throw failure("invalidResponse");
    return result;
  };
  return {
    messageChanges: (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      sinceState: string,
      maxChanges?: number,
    ) => change(changes, "Email", actor, session, accountId, sinceState, maxChanges),
    mailboxChanges: (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      sinceState: string,
      maxChanges?: number,
    ) => change(mailboxChanges, "Mailbox", actor, session, accountId, sinceState, maxChanges),
    threadChanges: (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      sinceState: string,
      maxChanges?: number,
    ) => change(changes, "Thread", actor, session, accountId, sinceState, maxChanges),
  };
}
