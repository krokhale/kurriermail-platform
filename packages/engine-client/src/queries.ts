import { z } from "zod";
import {
  type Call,
  canonicalUuid,
  createMethodCaller,
  type Failure,
  opaqueState,
  read,
} from "./method";
import type { Actor, JmapSession } from "./types";

const unsigned = z.number().int().min(0).max(Number.MAX_SAFE_INTEGER);
const signed = z.number().int().min(-Number.MAX_SAFE_INTEGER).max(Number.MAX_SAFE_INTEGER);
const wellFormed = (value: string) => Buffer.from(value, "utf8").toString("utf8") === value;
const query = z.object({
  accountId: canonicalUuid,
  queryState: opaqueState.min(1).refine(wellFormed),
  canCalculateChanges: z.boolean(),
  position: unsigned,
  ids: z.array(canonicalUuid).max(1000),
  total: unsigned.optional(),
  limit: unsigned.optional(),
});
const queryText = z
  .string()
  .refine(
    (value) =>
      Buffer.byteLength(value, "utf8") <= 1024 && !value.includes("\0") && wellFormed(value),
  );
const filterCondition = z
  .object({
    inMailbox: canonicalUuid.optional(),
    inMailboxOtherThan: z.array(canonicalUuid).max(100).optional(),
    before: z.iso.datetime({ offset: true }).optional(),
    after: z.iso.datetime({ offset: true }).optional(),
    minSize: unsigned.optional(),
    maxSize: unsigned.optional(),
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
    position: signed.optional(),
    anchor: canonicalUuid.optional(),
    anchorOffset: signed.optional(),
    limit: unsigned.nullable().optional(),
    calculateTotal: z.boolean().optional(),
    collapseThreads: z.boolean().optional(),
  })
  .strict();
export type MessageQuery = z.output<typeof queryInput>;
export type MessageFilter = z.output<typeof filter>;
type QueryWindow = Pick<MessageQuery, "limit" | "calculateTotal" | "position" | "anchor">;

// One concrete native Email query binder serves the public helper and every
// query alias in the seven-call mailbox page. It never sorts or deduplicates IDs.
export function bindEmailQueryResult(
  value: unknown,
  accountId: string,
  input: QueryWindow,
  failure: Failure,
) {
  const result = read(query, value, failure);
  const bound = Math.min(input.limit ?? 1000, 1000);
  const position = input.position ?? 0;
  if (
    result.accountId !== accountId ||
    new Set(result.ids).size !== result.ids.length ||
    (result.limit !== undefined && result.limit > bound) ||
    result.ids.length > Math.min(bound, result.limit ?? bound) ||
    (result.total !== undefined) !== (input.calculateTotal === true) ||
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

export function createQueryClient(call: Call, failure: Failure) {
  const method = createMethodCaller(call, failure);
  return {
    queryMessages: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      input: MessageQuery = {},
    ) => {
      const target = canonicalUuid.parse(accountId);
      const selected = queryInput.parse(input);
      // Keep the historical typed default explicit while raw null/omission now
      // share the native server limit. Caller-owned input is never changed.
      const request = { ...selected, limit: selected.limit === undefined ? 50 : selected.limit };
      return bindEmailQueryResult(
        await method(actor, session, "Email/query", { accountId: target, ...request }),
        target,
        request,
        failure,
      );
    },
  };
}
