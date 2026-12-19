import { z } from "zod";
import { createChangesClient } from "./changes";
import { createImportClient } from "./imports";
import { mailboxGetResult } from "./mailboxes";
import { messagePatch } from "./messages";
import {
  bindGetResult,
  type Call,
  canonicalUuid,
  createMethodCaller,
  type Failure,
  getIds,
  methodError,
  methodResult,
  read,
} from "./method";
import { bodyStructure, partBlobId, structureProperties } from "./mime";
import { bindEmailQueryResult, createQueryClient } from "./queries";
import { replyContext, supportsReplyContext } from "./reply-context";
import { type Actor, JMAP_MAIL, JMAP_PREVIEW, type JmapSession } from "./types";

export type { MailboxChanges, MailChanges } from "./changes";
export type { Mailbox } from "./mailboxes";
export type { EmailBodyPart } from "./mime";
export type { MessageFilter, MessageQuery } from "./queries";

const id = z.uuid();
const state = z.string().max(2048);
const address = z.object({ name: z.string().nullable().optional(), email: z.string() });
const membership = z.record(z.string(), z.literal(true));
const part = z.object({
  partId: z.string(),
  blobId: partBlobId.nullable().optional(),
  type: z.string().optional(),
  name: z.string().nullable().optional(),
  charset: z.string().nullable().optional(),
  size: z.number().int().nonnegative().optional(),
});
export const emailSchema = z.object({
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
const summary = emailSchema.omit({
  textBody: true,
  htmlBody: true,
  attachments: true,
  bodyValues: true,
});
const summaryProperties = Object.keys(summary.shape);
export type EmailSummary = z.infer<typeof summary>;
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
export type Email = z.infer<typeof emailSchema>;
export type MessagePatch = z.input<typeof messagePatch>;
const thread = z.object({ id, emailIds: z.array(id) });
export type Thread = z.infer<typeof thread>;
const reply = z
  .object({
    accountId: id,
    emailId: id,
    to: z.array(address),
    cc: z.array(address),
    subject: z.string(),
    inReplyTo: z.array(z.string()).max(100),
    references: z.array(z.string()).max(100),
    kurrierReplyContext: replyContext.nullable().optional(),
  })
  .transform(({ kurrierReplyContext, ...rest }) => ({
    ...rest,
    ...(kurrierReplyContext === undefined ? {} : { replyContext: kurrierReplyContext }),
  }));
export type PreparedReply = z.infer<typeof reply>;

export function createMailClient(call: Call, failure: Failure) {
  const method = createMethodCaller(call, failure);
  const parse = <T>(schema: z.ZodType<T>, value: unknown) => read(schema, value, failure);
  const account = (accountId: string) => id.parse(accountId);
  const resultAccount = <T extends { accountId: string }>(result: T, accountId: string): T => {
    if (result.accountId !== accountId) throw failure("invalidResponse");
    return result;
  };
  return {
    ...createChangesClient(call, failure),
    ...createImportClient(call, failure),
    ...createQueryClient(call, failure),
    // First-page mailbox view: seven standard method calls in one request.
    // Thread predicates aggregate ALL live members rather than the latest Email.
    // Like ordinary JMAP batches, this is ordered reads, not an atomic snapshot.
    getMailboxPage: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      mailboxId: string,
      limit = 50,
    ) => {
      const accountIdValue = canonicalUuid.parse(accountId),
        mailboxIdValue = canonicalUuid.parse(mailboxId);
      const pageLimit = z.number().int().min(0).max(100).parse(limit);
      const base = {
        accountId: accountIdValue,
        sort: [{ property: "receivedAt", isAscending: false }],
        collapseThreads: true,
        limit: pageLimit,
        calculateTotal: true,
      };
      const reference = (resultOf: string, name: string, path: string) => ({
        resultOf,
        name,
        path,
      });
      const result = await call(actor, session, [
        ["Email/query", { ...base, filter: { inMailbox: mailboxIdValue } }, "query"],
        [
          "Email/get",
          {
            accountId: accountIdValue,
            "#ids": reference("query", "Email/query", "/ids"),
            properties: summaryProperties,
          },
          "emails",
        ],
        [
          "Thread/get",
          {
            accountId: accountIdValue,
            "#ids": reference("emails", "Email/get", "/list/*/threadId"),
          },
          "threads",
        ],
        [
          "Email/query",
          {
            ...base,
            filter: {
              operator: "AND",
              conditions: [
                { inMailbox: mailboxIdValue },
                { operator: "NOT", conditions: [{ allInThreadHaveKeyword: "$seen" }] },
              ],
            },
          },
          "unreadQuery",
        ],
        [
          "Email/get",
          {
            accountId: accountIdValue,
            "#ids": reference("unreadQuery", "Email/query", "/ids"),
            properties: ["id", "threadId"],
          },
          "unread",
        ],
        [
          "Email/query",
          { ...base, filter: { inMailbox: mailboxIdValue, someInThreadHaveKeyword: "$flagged" } },
          "starredQuery",
        ],
        [
          "Email/get",
          {
            accountId: accountIdValue,
            "#ids": reference("starredQuery", "Email/query", "/ids"),
            properties: ["id", "threadId"],
          },
          "starred",
        ],
      ]);
      const item = <T extends { accountId: string }>(
        schema: z.ZodType<T>,
        name: string,
        callId: string,
      ) => resultAccount(parse(schema, methodResult(result, name, callId, failure)), accountId);
      const selected = bindEmailQueryResult(
        methodResult(result, "Email/query", "query", failure),
        accountIdValue,
        base,
        failure,
      );
      const emails = bindGetResult(
        item(
          z.object({ accountId: id, state, list: z.array(summary), notFound: z.array(z.string()) }),
          "Email/get",
          "emails",
        ),
        accountIdValue,
        selected.ids,
        failure,
      );
      const selectedThreads = [...new Set(emails.list.map((email) => email.threadId))];
      if (selectedThreads.some((value) => !canonicalUuid.safeParse(value).success))
        throw failure("invalidResponse");
      const threads = bindGetResult(
        item(
          z.object({ accountId: id, state, list: z.array(thread), notFound: z.array(id) }),
          "Thread/get",
          "threads",
        ),
        accountIdValue,
        selectedThreads,
        failure,
      );
      const statusSchema = z.object({
        accountId: id,
        state,
        list: z.array(z.object({ id, threadId: id })),
        notFound: z.array(z.string()),
      });
      const unreadQuery = bindEmailQueryResult(
          methodResult(result, "Email/query", "unreadQuery", failure),
          accountIdValue,
          base,
          failure,
        ),
        starredQuery = bindEmailQueryResult(
          methodResult(result, "Email/query", "starredQuery", failure),
          accountIdValue,
          base,
          failure,
        );
      const unread = bindGetResult(
          item(statusSchema, "Email/get", "unread"),
          accountIdValue,
          unreadQuery.ids,
          failure,
        ),
        starred = bindGetResult(
          item(statusSchema, "Email/get", "starred"),
          accountIdValue,
          starredQuery.ids,
          failure,
        );
      if (
        [...unread.list, ...starred.list].some(
          (email) => !canonicalUuid.safeParse(email.threadId).success,
        )
      )
        throw failure("invalidResponse");
      const unreadIds = new Set(unread.list.map((email) => email.threadId)),
        starredIds = new Set(starred.list.map((email) => email.threadId));
      const byId = new Map(emails.list.map((email) => [email.id, email]));
      const list = selected.ids.flatMap((id) => {
        const email = byId.get(id);
        return email ? [email] : [];
      });
      return {
        query: selected,
        messages: emails,
        threads,
        unreadQuery,
        starredQuery,
        list,
        flags: Object.fromEntries(
          list.map((email) => [
            email.threadId,
            { unread: unreadIds.has(email.threadId), starred: starredIds.has(email.threadId) },
          ]),
        ),
      };
    },
    getThreads: async (actor: Actor, session: JmapSession, accountId: string, ids: string[]) => {
      const target = canonicalUuid.parse(accountId);
      const selected = getIds.parse(ids);
      return bindGetResult(
        parse(
          z.object({ accountId: id, state, list: z.array(thread), notFound: z.array(id) }),
          await method(actor, session, "Thread/get", {
            accountId: target,
            ids: selected,
          }),
        ),
        target,
        selected,
        failure,
      );
    },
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
      if (
        supportsReplyContext(session) !== Object.hasOwn(result, "replyContext") ||
        (result.replyContext && result.replyContext.parentEmailId !== emailId)
      )
        throw failure("invalidResponse");
      return result;
    },
    getMailboxes: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      ids: string[] | null = null,
    ) => {
      const target = canonicalUuid.parse(accountId);
      const selected = getIds.nullable().parse(ids);
      return bindGetResult(
        parse(
          mailboxGetResult,
          await method(actor, session, "Mailbox/get", {
            accountId: target,
            ids: selected,
          }),
        ),
        target,
        selected,
        failure,
      );
    },
    getMessageSummaries: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      ids: string[],
    ) => {
      const target = canonicalUuid.parse(accountId);
      const selected = getIds.parse(ids);
      return bindGetResult(
        parse(
          z.object({ accountId: id, state, list: z.array(summary), notFound: z.array(z.string()) }),
          await method(actor, session, "Email/get", {
            accountId: target,
            ids: selected,
            properties: summaryProperties,
          }),
        ),
        target,
        selected,
        failure,
      );
    },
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
      const target = canonicalUuid.parse(accountId);
      const selected = getIds.parse(ids);
      return bindGetResult(
        parse(
          z.object({
            accountId: id,
            state,
            list: z.array(emailSchema),
            notFound: z.array(z.string()),
          }),
          await method(actor, session, "Email/get", {
            accountId: target,
            ids: selected,
            ...fields,
          }),
        ),
        target,
        selected,
        failure,
      );
    },
    getMessageStructure: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      emailId: string,
      includeHeaders = false,
    ) => {
      if (
        !session.capabilities[JMAP_MAIL] &&
        !z
          .object({ features: z.object({ mimeStructure: z.literal(true) }) })
          .safeParse(session.capabilities[JMAP_PREVIEW]).success
      )
        throw failure("unsupportedCapability");
      const target = canonicalUuid.parse(accountId);
      const selected = [canonicalUuid.parse(emailId)];
      return bindGetResult(
        parse(
          z.object({
            accountId: id,
            state,
            list: z.array(z.object({ id, bodyStructure })).max(1),
            notFound: z.array(id),
          }),
          await method(actor, session, "Email/get", {
            accountId: target,
            ids: selected,
            properties: ["id", "bodyStructure"],
            bodyProperties: [
              ...structureProperties,
              ...(z.boolean().parse(includeHeaders) ? ["headers"] : []),
            ],
          }),
        ),
        target,
        selected,
        failure,
      );
    },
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
  };
}
