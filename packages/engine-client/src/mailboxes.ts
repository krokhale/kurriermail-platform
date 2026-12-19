import { z } from "zod";
import {
  bindGetResult,
  type Call,
  canonicalUuid,
  createMethodCaller,
  type Failure,
  methodResult,
  read,
} from "./method";
import { type Actor, JMAP_MAIL, JMAP_PREVIEW, type JmapResponse, type JmapSession } from "./types";

const id = z.uuid();
const state = z.string().min(1).max(2048);
// One unchanged Mailbox projection serves the existing Get and query-page helpers.
export const mailboxSchema = z.object({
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
export const mailboxGetResult = z.object({
  accountId: id,
  state: z.string().max(2048),
  list: z.array(mailboxSchema),
  notFound: z.array(z.string()),
});
export type Mailbox = z.infer<typeof mailboxSchema>;
const unsigned = z.number().int().min(0).max(Number.MAX_SAFE_INTEGER);
const signed = z.number().int().min(-Number.MAX_SAFE_INTEGER).max(Number.MAX_SAFE_INTEGER);
const text = (bytes: number) =>
  z
    .string()
    .refine(
      (value) =>
        Buffer.byteLength(value, "utf8") <= bytes &&
        !value.includes("\0") &&
        Buffer.from(value, "utf8").toString("utf8") === value,
    );
const condition = z
  .object({
    parentId: canonicalUuid.nullable().optional(),
    name: text(1024).optional(),
    role: text(255).nullable().optional(),
    hasAnyRole: z.boolean().optional(),
    isSubscribed: z.boolean().optional(),
  })
  .strict();
export type MailboxFilter =
  | z.infer<typeof condition>
  | {
      operator: "AND" | "OR" | "NOT";
      conditions: MailboxFilter[];
    };
const filterShape: z.ZodType<MailboxFilter> = z.lazy(() =>
  z.union([
    condition,
    z.object({ operator: z.enum(["AND", "OR", "NOT"]), conditions: z.array(filterShape) }).strict(),
  ]),
);
function boundedFilter(value: unknown): boolean {
  const pending = [{ value, depth: 1 }];
  let budget = 64;
  while (pending.length) {
    const item = pending.pop();
    if (
      !item ||
      item.depth > 8 ||
      budget-- <= 0 ||
      !item.value ||
      typeof item.value !== "object" ||
      Array.isArray(item.value)
    )
      return false;
    if ("operator" in item.value) {
      if (
        !("conditions" in item.value) ||
        !Array.isArray(item.value.conditions) ||
        item.value.conditions.length > budget
      )
        return false;
      for (const value of item.value.conditions) pending.push({ value, depth: item.depth + 1 });
    } else {
      budget -= Object.keys(item.value).length;
      if (budget < 0) return false;
    }
  }
  return true;
}
const queryInput = z
  .object({
    filter: z
      .unknown()
      .refine(boundedFilter, "Mailbox filter exceeds supported complexity")
      .pipe(filterShape)
      .nullable()
      .optional(),
    sort: z
      .array(
        z
          .object({
            property: z.enum(["name", "sortOrder"]),
            isAscending: z.boolean().optional(),
            collation: text(1024).optional(),
          })
          .strict(),
      )
      .max(4)
      .nullable()
      .optional(),
    position: signed.optional(),
    anchor: canonicalUuid.nullable().optional(),
    anchorOffset: signed.optional(),
    limit: unsigned.max(1000).nullable().optional(),
    calculateTotal: z.boolean().optional(),
    sortAsTree: z.boolean().optional(),
    filterAsTree: z.boolean().optional(),
  })
  .strict();
const pageInput = queryInput.extend({ limit: unsigned.max(100).default(50) });
const queryResult = z.object({
  accountId: canonicalUuid,
  queryState: z.string().max(2048),
  canCalculateChanges: z.boolean(),
  position: unsigned,
  ids: z.array(canonicalUuid).max(1000),
  total: unsigned.optional(),
  limit: unsigned.optional(),
});
export type MailboxQuery = z.output<typeof queryInput>;
export type MailboxPageQuery = Omit<MailboxQuery, "limit"> & { limit?: number };
export type MailboxQueryResult = z.infer<typeof queryResult>;
export type MailboxListPage = {
  query: MailboxQueryResult;
  mailboxes: z.infer<typeof mailboxGetResult>;
};

function supportsQuery(session: JmapSession, page: boolean): boolean {
  if (z.object({}).safeParse(session.capabilities[JMAP_MAIL]).success) return true;
  return z
    .object({
      features: z.object({
        mailboxQuery: z.literal(true),
        ...(page ? { resultReferences: z.literal(true) } : {}),
      }),
    })
    .safeParse(session.capabilities[JMAP_PREVIEW]).success;
}
function bindQuery(
  result: MailboxQueryResult,
  accountId: string,
  input: MailboxQuery,
  failure: Failure,
): MailboxQueryResult {
  const maximum = Math.min(input.limit ?? 1000, result.limit ?? 1000);
  const position = input.position ?? 0;
  if (
    result.accountId !== accountId ||
    new Set(result.ids).size !== result.ids.length ||
    result.ids.length > maximum ||
    (result.total !== undefined) !== !!input.calculateTotal ||
    (input.anchor == null && position >= 0 && result.position !== position) ||
    (input.anchor == null &&
      position < 0 &&
      result.total !== undefined &&
      result.position !== Math.max(0, result.total + position)) ||
    (result.total !== undefined &&
      result.ids.length > 0 &&
      (result.position >= result.total || result.ids.length > result.total - result.position))
  )
    throw failure("invalidResponse");
  return result;
}
const creationId = z
  .string()
  .min(1)
  .max(255)
  .regex(/^[A-Za-z0-9_-]+$/);
// References are wire IDs, not transformations of ordinary UUID parents.
const parentId = z.union([id, z.string().regex(/^#[A-Za-z0-9_-]{1,255}$/)]).nullable();
const name = z
  .string()
  .min(1)
  .refine(
    (value) =>
      value.length <= 180 &&
      Buffer.byteLength(value, "utf8") <= 180 &&
      Buffer.from(value, "utf8").toString("utf8") === value &&
      !/[/\p{Cc}]/u.test(value) &&
      value !== "." &&
      value !== "..",
  );
const patch = z.object({ name: name.optional(), parentId: parentId.optional() }).strict();
const input = z
  .object({
    ifInState: state,
    create: z.record(creationId, patch.extend({ name })).default({}),
    update: z.record(id, patch).default({}),
    destroy: z.array(id).default([]),
  })
  .strict()
  .superRefine((value, context) => {
    if (
      Object.keys(value.create).length + Object.keys(value.update).length + value.destroy.length >
      100
    )
      context.addIssue({ code: "custom", message: "At most 100 mailbox operations are supported" });
    if (
      new Set(value.destroy).size !== value.destroy.length ||
      value.destroy.some((key) => Object.hasOwn(value.update, key))
    )
      context.addIssue({
        code: "custom",
        path: ["destroy"],
        message: "Mailbox operations must not overlap",
      });
  });
const itemError = z.object({
  type: z.enum([
    "notFound",
    "forbidden",
    "alreadyExists",
    "invalidProperties",
    "invalidPatch",
    "willDestroy",
    "mailboxHasEmail",
    "mailboxHasChild",
    "overQuota",
    "tooLarge",
    "rateLimit",
    "serverFail",
  ]),
  properties: z
    .array(z.enum(["name", "parentId"]))
    .max(100)
    .optional(),
});
const response = z.object({
  accountId: id,
  oldState: state.nullable(),
  newState: state,
  created: z.record(creationId, z.object({ id })).nullable(),
  notCreated: z.record(creationId, itemError).nullable(),
  updated: z.record(id, z.null()).nullable(),
  notUpdated: z.record(id, itemError).nullable(),
  destroyed: z.array(id).nullable(),
  notDestroyed: z.record(id, itemError).nullable(),
});
export type MailboxSetInput = z.input<typeof input>;
export type MailboxSetResult = z.infer<typeof response>;

function partition(expected: string[], successful: string[], failed: string[]) {
  const all = [...successful, ...failed];
  const requested = new Set(expected);
  return (
    all.length === requested.size &&
    new Set(all).size === all.length &&
    all.every((key) => requested.has(key))
  );
}

export function createMailboxClient(call: Call, failure: Failure) {
  const method = createMethodCaller(call, failure);
  return {
    queryMailboxes: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      values: MailboxQuery = {},
    ): Promise<MailboxQueryResult> => {
      const account = canonicalUuid.parse(accountId),
        value = queryInput.parse(values);
      if (!supportsQuery(session, false)) throw failure("unsupportedCapability");
      return bindQuery(
        read(
          queryResult,
          await method(actor, session, "Mailbox/query", {
            accountId: account,
            ...value,
          }),
          failure,
        ),
        account,
        value,
        failure,
      );
    },
    // Ordered reads share one request, but do not constitute an atomic snapshot.
    getMailboxListPage: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      values: MailboxPageQuery = {},
    ): Promise<MailboxListPage> => {
      const account = canonicalUuid.parse(accountId),
        value = pageInput.parse(values);
      if (!supportsQuery(session, true)) throw failure("unsupportedCapability");
      let result: JmapResponse;
      try {
        result = await call(actor, session, [
          ["Mailbox/query", { accountId: account, ...value }, "query"],
          [
            "Mailbox/get",
            {
              accountId: account,
              "#ids": { resultOf: "query", name: "Mailbox/query", path: "/ids" },
            },
            "mailboxes",
          ],
        ]);
      } catch (error) {
        if (error instanceof z.ZodError) throw failure("invalidResponse");
        throw error;
      }
      if (
        result.methodResponses.length !== 2 ||
        result.methodResponses.filter((entry) => entry[2] === "query").length !== 1 ||
        result.methodResponses.filter((entry) => entry[2] === "mailboxes").length !== 1
      )
        throw failure("invalidResponse");
      const query = bindQuery(
        read(queryResult, methodResult(result, "Mailbox/query", "query", failure), failure),
        account,
        value,
        failure,
      );
      const mailboxes = bindGetResult(
        read(mailboxGetResult, methodResult(result, "Mailbox/get", "mailboxes", failure), failure),
        account,
        query.ids,
        failure,
      );
      return { query, mailboxes };
    },
    // The engine has no durable Mailbox/set replay journal. Keep the caller's
    // original state guard and never retry, even after an uncertain response.
    setMailboxes: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      values: MailboxSetInput,
    ) => {
      const account = id.parse(accountId);
      const value = input.parse(values);
      const result = read(
        response,
        await method(actor, session, "Mailbox/set", {
          accountId: account,
          ...value,
        }),
        failure,
      );
      const created = Object.keys(result.created ?? {});
      const createdIds = Object.values(result.created ?? {}).map((item) => item.id);
      if (
        result.accountId !== account ||
        !partition(Object.keys(value.create), created, Object.keys(result.notCreated ?? {})) ||
        !partition(
          Object.keys(value.update),
          Object.keys(result.updated ?? {}),
          Object.keys(result.notUpdated ?? {}),
        ) ||
        !partition(value.destroy, result.destroyed ?? [], Object.keys(result.notDestroyed ?? {})) ||
        new Set(createdIds).size !== createdIds.length
      )
        throw failure("invalidResponse");
      return result;
    },
  };
}
