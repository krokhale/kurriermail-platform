import { z } from "zod";
import { createMethodCaller, methodError, read, type Call, type Failure } from "./method";
import type { Actor, JmapSession } from "./types";

const id = z.uuid();
const state = z.string().max(2048);
const address = z.object({ name: z.string().nullable().optional(), email: z.string() });
const membership = z.record(z.string(), z.literal(true));
const part = z.object({
  partId: z.string(),
  type: z.string().optional(),
  name: z.string().nullable().optional(),
  charset: z.string().nullable().optional(),
  size: z.number().int().nonnegative().optional(),
});
const mailbox = z.object({
  id,
  name: z.string(),
  role: z.string().nullable(),
  parentId: id.nullable(),
  sortOrder: z.number().int(),
  totalEmails: z.number().int().nonnegative(),
  unreadEmails: z.number().int().nonnegative(),
  totalThreads: z.number().int().nonnegative(),
  unreadThreads: z.number().int().nonnegative(),
  isSubscribed: z.boolean(),
  myRights: z.record(z.string(), z.boolean()),
});
const email = z.object({
  id,
  blobId: z.string(),
  threadId: id,
  mailboxIds: membership,
  keywords: membership,
  size: z.number().int().nonnegative(),
  receivedAt: z.string(),
  subject: z.string().nullable(),
  from: z.array(address).nullable(),
  to: z.array(address).nullable(),
  cc: z.array(address).nullable(),
  bcc: z.array(address).nullable(),
  replyTo: z.array(address).nullable(),
  sender: z.array(address).nullable(),
  messageId: z.array(z.string()).nullable(),
  inReplyTo: z.array(z.string()).nullable(),
  references: z.array(z.string()).nullable(),
  sentAt: z.string().nullable(),
  preview: z.string(),
  hasAttachment: z.boolean(),
  textBody: z.array(part),
  htmlBody: z.array(part),
  attachments: z.array(part),
  bodyValues: z.record(
    z.string(),
    z.object({
      value: z.string(),
      isTruncated: z.boolean(),
      isEncodingProblem: z.boolean(),
    }),
  ),
});
const changes = z.object({
  accountId: id,
  oldState: state,
  newState: state,
  hasMoreChanges: z.boolean(),
  created: z.array(id),
  updated: z.array(id),
  destroyed: z.array(id),
});
const query = z.object({
  accountId: id,
  queryState: state,
  canCalculateChanges: z.boolean(),
  position: z.number().int().nonnegative(),
  ids: z.array(id),
  total: z.number().int().nonnegative().optional(),
  limit: z.number().int().nonnegative().optional(),
});
const queryInput = z
  .object({
    filter: z
      .object({
        inMailbox: id.optional(),
        hasKeyword: z.string().optional(),
        notKeyword: z.string().optional(),
      })
      .strict()
      .optional(),
    sort: z
      .array(
        z
          .object({ property: z.literal("receivedAt"), isAscending: z.boolean().optional() })
          .strict(),
      )
      .optional(),
    position: z.number().int().nonnegative().optional(),
    limit: z.number().int().min(0).max(1000).optional(),
    calculateTotal: z.boolean().optional(),
    collapseThreads: z.boolean().optional(),
  })
  .strict();
const messagePatch = z.record(
  z.string().regex(/^(keywords|mailboxIds)(\/[^\r\n]+)?$/),
  z.union([membership, z.literal(true), z.null()]),
);
const itemError = z.object({ type: z.string() });
const setResult = z.object({
  accountId: id,
  oldState: state.nullable(),
  newState: state,
  updated: z.record(z.string(), z.unknown()).nullable().optional(),
  notUpdated: z.record(z.string(), itemError).nullable().optional(),
  destroyed: z.array(id).nullable().optional(),
  notDestroyed: z.record(z.string(), itemError).nullable().optional(),
});
export type Mailbox = z.infer<typeof mailbox>;
export type Email = z.infer<typeof email>;
export type MailChanges = z.infer<typeof changes>;
export type MessageQuery = z.input<typeof queryInput>;
export type MessagePatch = z.input<typeof messagePatch>;
const thread = z.object({ id, emailIds: z.array(id) });
export type Thread = z.infer<typeof thread>;
const reply = z.object({
  accountId: id,
  emailId: id,
  to: z.array(address),
  cc: z.array(address),
  subject: z.string(),
  inReplyTo: z.array(z.string()).max(100),
  references: z.array(z.string()).max(100),
});
export type PreparedReply = z.infer<typeof reply>;

export function createMailClient(call: Call, failure: Failure) {
  const method = createMethodCaller(call, failure);
  const parse = <T>(schema: z.ZodType<T>, value: unknown) => read(schema, value, failure);
  const account = (accountId: string) => id.parse(accountId);
  const resultAccount = <T extends { accountId: string }>(result: T, accountId: string): T => {
    if (result.accountId !== accountId) throw failure("invalidResponse");
    return result;
  };
  const change = async (
    actor: Actor,
    session: JmapSession,
    accountId: string,
    kind: "Email" | "Mailbox" | "Thread",
    sinceState: string,
    maxChanges?: number,
  ) =>
    resultAccount(
      parse(
        changes,
        await method(actor, session, `${kind}/changes`, {
          accountId: account(accountId),
          sinceState: state.parse(sinceState),
          ...(maxChanges === undefined
            ? {}
            : { maxChanges: z.number().int().min(1).max(1000).parse(maxChanges) }),
        }),
      ),
      accountId,
    );
  return {
    getThreads: async (actor: Actor, session: JmapSession, accountId: string, ids: string[]) =>
      resultAccount(
        parse(
          z.object({ accountId: id, state, list: z.array(thread), notFound: z.array(id) }),
          await method(actor, session, "Thread/get", {
            accountId: account(accountId),
            ids: z.array(id).max(100).parse(ids),
          }),
        ),
        accountId,
      ),
    threadChanges: (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      sinceState: string,
      maxChanges?: number,
    ) => change(actor, session, accountId, "Thread", sinceState, maxChanges),
    prepareReply: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      emailId: string,
      replyAll = false,
    ) => {
      const result = resultAccount(
        parse(
          reply,
          await method(actor, session, "Email/prepareReply", {
            accountId: account(accountId),
            emailId: id.parse(emailId),
            replyAll: z.boolean().parse(replyAll),
          }),
        ),
        accountId,
      );
      if (result.emailId !== emailId) throw failure("invalidResponse");
      return result;
    },
    getMailboxes: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      ids: string[] | null = null,
    ) =>
      resultAccount(
        parse(
          z.object({ accountId: id, state, list: z.array(mailbox), notFound: z.array(z.string()) }),
          await method(actor, session, "Mailbox/get", {
            accountId: account(accountId),
            ids: z.array(id).max(100).nullable().parse(ids),
          }),
        ),
        accountId,
      ),
    queryMessages: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      input: MessageQuery = {},
    ) =>
      resultAccount(
        parse(
          query,
          await method(actor, session, "Email/query", {
            accountId: account(accountId),
            ...queryInput.parse(input),
          }),
        ),
        accountId,
      ),
    getMessages: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      ids: string[],
      options: {
        fetchTextBodyValues?: boolean;
        fetchHTMLBodyValues?: boolean;
        fetchAllBodyValues?: boolean;
        maxBodyValueBytes?: number;
      } = {},
    ) => {
      const fields = z
        .object({
          fetchTextBodyValues: z.boolean().optional(),
          fetchHTMLBodyValues: z.boolean().optional(),
          fetchAllBodyValues: z.boolean().optional(),
          maxBodyValueBytes: z.number().int().min(0).max(65536).optional(),
        })
        .strict()
        .parse(options);
      return resultAccount(
        parse(
          z.object({ accountId: id, state, list: z.array(email), notFound: z.array(z.string()) }),
          await method(actor, session, "Email/get", {
            accountId: account(accountId),
            ids: z.array(id).max(100).parse(ids),
            ...fields,
          }),
        ),
        accountId,
      );
    },
    messageChanges: (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      sinceState: string,
      maxChanges?: number,
    ) => change(actor, session, accountId, "Email", sinceState, maxChanges),
    mailboxChanges: (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      sinceState: string,
      maxChanges?: number,
    ) => change(actor, session, accountId, "Mailbox", sinceState, maxChanges),
    updateMessage: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      emailId: string,
      patch: MessagePatch,
      ifInState: string,
    ) => {
      const emailIdValue = id.parse(emailId);
      const result = resultAccount(
        parse(
          setResult,
          await method(actor, session, "Email/set", {
            accountId: account(accountId),
            ifInState: state.parse(ifInState),
            update: { [emailIdValue]: messagePatch.parse(patch) },
          }),
        ),
        accountId,
      );
      const error = result.notUpdated?.[emailIdValue];
      if (error) throw methodError(failure, error.type);
      if (!result.updated || !(emailIdValue in result.updated)) throw failure("invalidResponse");
      return result;
    },
    importMessages: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      emails: Record<
        string,
        {
          blobId: string;
          mailboxIds: Record<string, true>;
          keywords?: Record<string, true>;
          receivedAt?: string;
        }
      >,
      ifInState?: string,
    ) => {
      const input = z
        .record(
          z.string().min(1).max(128),
          z
            .object({
              blobId: z.string().min(1).max(128),
              mailboxIds: membership,
              keywords: membership.optional(),
              receivedAt: z.iso.datetime({ offset: true }).optional(),
            })
            .strict(),
        )
        .parse(emails);
      return resultAccount(
        parse(
          z.object({
            accountId: id,
            oldState: state.nullable(),
            newState: state,
            created: z
              .record(
                z.string(),
                z.object({
                  id,
                  blobId: z.string(),
                  threadId: id,
                  size: z.number().int().nonnegative(),
                }),
              )
              .nullable()
              .optional(),
            notCreated: z.record(z.string(), itemError).nullable().optional(),
          }),
          await method(actor, session, "Email/import", {
            accountId: account(accountId),
            emails: input,
            ...(ifInState === undefined ? {} : { ifInState: state.parse(ifInState) }),
          }),
        ),
        accountId,
      );
    },
  };
}
