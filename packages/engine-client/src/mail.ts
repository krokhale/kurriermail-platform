import { z } from "zod";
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
import { replyContext, supportsReplyContext } from "./reply-context";
import { type Actor, JMAP_MAIL, JMAP_PREVIEW, type JmapSession } from "./types";

export type { EmailBodyPart } from "./mime";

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
const queryText = z
  .string()
  .refine((value) => Buffer.byteLength(value, "utf8") <= 1024 && !value.includes("\0"));
const filterCondition = z
  .object({
    inMailbox: id.optional(),
    inMailboxOtherThan: z.array(id).max(100).optional(),
    before: z.iso.datetime({ offset: true }).optional(),
    after: z.iso.datetime({ offset: true }).optional(),
    minSize: z.number().int().nonnegative().optional(),
    maxSize: z.number().int().nonnegative().optional(),
    hasAttachment: z.boolean().optional(),
    hasKeyword: queryText.optional(),
    notKeyword: queryText.optional(),
    allInThreadHaveKeyword: queryText.optional(),
    someInThreadHaveKeyword: queryText.optional(),
    noneInThreadHaveKeyword: queryText.optional(),
    subject: queryText.optional(),
    from: queryText.optional(),
    to: queryText.optional(),
    cc: queryText.optional(),
    bcc: queryText.optional(),
  })
  .strict();
const filterOperator = z
  .object({
    operator: z.enum(["AND", "OR", "NOT"]),
    get conditions(): z.ZodArray<z.ZodUnion<[typeof filterCondition, typeof filterOperator]>> {
      return z.array(z.union([filterCondition, filterOperator]));
    },
  })
  .strict();
const filter = z
  .unknown()
  .refine((value) => {
    const pending = [{ value, depth: 1 }];
    let budget = 64;
    while (pending.length) {
      const item = pending.pop()!;
      if (
        item.depth > 8 ||
        budget-- <= 0 ||
        !item.value ||
        typeof item.value !== "object" ||
        Array.isArray(item.value)
      )
        return false;
      if ("operator" in item.value) {
        if (!("conditions" in item.value) || !Array.isArray(item.value.conditions)) return false;
        if (item.value.conditions.length > budget) return false;
        for (const child of item.value.conditions)
          pending.push({ value: child, depth: item.depth + 1 });
      } else {
        budget -= Object.keys(item.value).length;
        if (budget < 0) return false;
      }
    }
    return true;
  }, "Query filter exceeds supported complexity")
  .pipe(z.union([filterCondition, filterOperator]));
const queryInput = z
  .object({
    filter: filter.optional(),
    sort: z
      .array(
        z
          .object({
            property: z.enum([
              "receivedAt",
              "size",
              "sentAt",
              "hasKeyword",
              "allInThreadHaveKeyword",
              "someInThreadHaveKeyword",
            ]),
            isAscending: z.boolean().optional(),
            keyword: queryText.optional(),
            collation: z.string().max(1024).optional(),
          })
          .strict()
          .refine(
            (sort) =>
              !["hasKeyword", "allInThreadHaveKeyword", "someInThreadHaveKeyword"].includes(
                sort.property,
              ) || sort.keyword !== undefined,
          ),
      )
      .max(4)
      .optional(),
    position: z.number().int().optional(),
    anchor: id.optional(),
    anchorOffset: z.number().int().optional(),
    limit: z.number().int().nonnegative().nullable().optional(),
    calculateTotal: z.boolean().optional(),
    collapseThreads: z.boolean().optional(),
  })
  .strict();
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
export type Email = z.infer<typeof emailSchema>;
export type MailChanges = z.infer<typeof changes>;
export type MessageQuery = z.output<typeof queryInput>;
export type MessageFilter = z.output<typeof filter>;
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
      const accountIdValue = account(accountId),
        mailboxIdValue = id.parse(mailboxId);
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
      const selected = item(query, "Email/query", "query");
      const emails = item(
        z.object({ accountId: id, state, list: z.array(summary), notFound: z.array(z.string()) }),
        "Email/get",
        "emails",
      );
      const threads = item(
        z.object({ accountId: id, state, list: z.array(thread), notFound: z.array(id) }),
        "Thread/get",
        "threads",
      );
      const statusSchema = z.object({
        accountId: id,
        state,
        list: z.array(z.object({ id, threadId: id })),
        notFound: z.array(z.string()),
      });
      const unreadQuery = item(query, "Email/query", "unreadQuery"),
        starredQuery = item(query, "Email/query", "starredQuery");
      const unread = item(statusSchema, "Email/get", "unread"),
        starred = item(statusSchema, "Email/get", "starred");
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
          z.object({ accountId: id, state, list: z.array(mailbox), notFound: z.array(z.string()) }),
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
