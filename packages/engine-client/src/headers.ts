import { z } from "zod";
import { type Call, type Failure, methodResult, read } from "./method";
import { headerSchema } from "./mime";
import { type Actor, JMAP_MAIL, JMAP_PREVIEW, type JmapSession } from "./types";

const name = z
  .string()
  .min(1)
  .max(255)
  .regex(/^[\x21-\x39\x3B-\x7E]+$/);
const form = z.enum(["Raw", "Text", "Addresses", "GroupedAddresses", "MessageIds", "Date", "URLs"]);
const selector = z
  .object({ name, form: form.default("Raw"), all: z.boolean().default(false) })
  .strict();
const optionsSchema = z.object({ includeRaw: z.boolean().optional() }).strict();
const opaqueId = z
  .string()
  .min(1)
  .max(255)
  .regex(/^[A-Za-z0-9_-]+$/);
const text = z.string().max(65536);
const address = z.object({ name: text.nullable(), email: text });
const addresses = z.array(address).max(65536);
const groups = z.array(z.object({ name: text.nullable(), addresses })).max(65536);
const ordinaryDate = z.iso.datetime({ offset: true });
const date = text.refine((value) => {
  if (ordinaryDate.safeParse(value).success) return true;
  // RFC3339 permits second 60. Substitute only for Zod's calendar/offset
  // validation; the returned string retains the exact leap second and offset.
  const leap = /^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:)60((?:\.\d+)?(?:Z|[+-]\d{2}:\d{2}))$/.exec(value);
  return leap !== null && ordinaryDate.safeParse(`${leap[1]}59${leap[2]}`).success;
});

// One bounded header block may contain far more addresses than MIME's 512 parts.
// Bound structure before schema traversal without decoding/normalizing any value.
function valueBound(value: unknown) {
  const pending = [{ value, depth: 0 }];
  let remaining = 4 * 65536;
  while (pending.length) {
    const item = pending.pop();
    if (!item || remaining-- <= 0 || item.depth > 8) return false;
    if (typeof item.value === "string" && item.value.length > 65536) return false;
    if (item.value !== null && typeof item.value === "object") {
      const values = Array.isArray(item.value) ? item.value : Object.values(item.value);
      if (values.length > remaining) return false;
      for (const value of values) pending.push({ value, depth: item.depth + 1 });
    }
  }
  return true;
}
function field<F extends z.infer<typeof form>, V extends z.ZodType>(format: F, value: V) {
  const base = z.object({ property: z.string().min(1).max(300), name, form: z.literal(format) });
  return z.discriminatedUnion("all", [
    base.extend({
      all: z.literal(false),
      value: z.unknown().refine(valueBound).pipe(value.nullable()),
    }),
    base.extend({
      all: z.literal(true),
      value: z.unknown().refine(valueBound).pipe(z.array(value).max(1024)),
    }),
  ]);
}
const rawHeaders = z.unknown().refine(valueBound).pipe(z.array(headerSchema).max(1024));
const headerField = z.discriminatedUnion("form", [
  field("Raw", text),
  field("Text", text),
  field("Addresses", addresses),
  field("GroupedAddresses", groups),
  field("MessageIds", z.array(text).min(1).max(65536).nullable()),
  field("Date", date.nullable()),
  field("URLs", z.array(text).max(65536).nullable()),
]);
const projection = z.object({
  fields: z.array(headerField).max(99),
  headers: rawHeaders.optional(),
});
const messageHeaders = projection.extend({ id: z.uuid() });
const parsedHeaders = projection.extend({ blobId: opaqueId });
const getResponse = z.object({
  accountId: z.uuid(),
  state: z.string().max(2048),
  list: z.array(messageHeaders).max(100),
  notFound: z.array(z.uuid()).max(100),
});
const parseResponse = z.object({
  accountId: z.uuid(),
  parsed: z.record(opaqueId, parsedHeaders).nullable(),
  notParsable: z.array(opaqueId).min(1).max(100).nullable(),
  notFound: z.array(opaqueId).min(1).max(100).nullable(),
});
export type HeaderForm = z.infer<typeof form>;
export type HeaderSelector = z.input<typeof selector>;
export type HeaderOptions = z.input<typeof optionsSchema>;
export type HeaderField = z.infer<typeof headerField>;
export type HeaderProjection = z.infer<typeof projection>;
export type MessageHeaders = z.infer<typeof getResponse>;
export type ParsedHeaders = z.infer<typeof parseResponse>;

const wireGet = z.object({
  accountId: z.uuid(),
  state: z.string().max(2048),
  list: z.array(z.object({ id: z.uuid() }).catchall(z.unknown())).max(100),
  notFound: z.array(z.uuid()).max(100),
});
const boundedMap = z
  .unknown()
  .refine(
    (value) =>
      value !== null &&
      typeof value === "object" &&
      !Array.isArray(value) &&
      Object.keys(value).length > 0 &&
      Object.keys(value).length <= 100,
  );
const wireParse = z.object({
  accountId: z.uuid(),
  parsed: boundedMap
    .pipe(z.record(opaqueId, z.object({ blobId: opaqueId }).catchall(z.unknown())))
    .nullable(),
  notParsable: z.array(opaqueId).min(1).max(100).nullable(),
  notFound: z.array(opaqueId).min(1).max(100).nullable(),
});
type Selection = z.infer<typeof selector> & { property: string };
function partition(expected: Set<string>, actual: string[]) {
  return (
    new Set(actual).size === actual.length &&
    expected.size === actual.length &&
    actual.every((id) => expected.has(id))
  );
}
export function createHeaderClient(call: Call, failure: Failure) {
  function prepare(session: JmapSession, values: HeaderSelector[], options: HeaderOptions) {
    const includeRaw = optionsSchema.parse(options).includeRaw === true;
    const selectors = z
      .array(selector)
      .max(includeRaw ? 98 : 99)
      .parse(values)
      .map((s) => ({
        ...s,
        property: `header:${s.name}:as${s.form}${s.all ? ":all" : ""}`,
      }));
    if (
      !session.capabilities[JMAP_MAIL] &&
      !z
        .object({ features: z.object({ headerProjections: z.literal(true) }) })
        .safeParse(session.capabilities[JMAP_PREVIEW]).success
    )
      throw failure("unsupportedCapability");
    return {
      includeRaw,
      selectors,
      unique: [...new Map(selectors.map((s) => [s.property, s])).values()],
    };
  }
  function project(
    row: Record<string, unknown>,
    selections: Selection[],
    includeRaw: boolean,
  ): HeaderProjection {
    const fields = selections.map((selection) => {
      if (!Object.hasOwn(row, selection.property)) throw failure("invalidResponse");
      return read(headerField, { ...selection, value: row[selection.property] }, failure);
    });
    const headers = includeRaw ? read(rawHeaders, row.headers, failure) : undefined;
    return { fields, ...(headers ? { headers } : {}) };
  }
  async function request(
    actor: Actor,
    session: JmapSession,
    method: string,
    args: Record<string, import("./types").Json>,
  ) {
    const result = await call(actor, session, [[method, args, "headers"]]);
    if (result.methodResponses.length !== 1 || result.methodResponses[0]?.[2] !== "headers")
      throw failure("invalidResponse");
    return methodResult(result, method, "headers", failure);
  }
  return {
    getMessageHeaders: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      ids: string[],
      selectors: HeaderSelector[],
      options: HeaderOptions = {},
    ): Promise<MessageHeaders> => {
      const account = z.uuid().parse(accountId),
        input = z.array(z.uuid()).max(100).parse(ids);
      const selection = prepare(session, selectors, options);
      const wire = read(
        wireGet,
        await request(actor, session, "Email/get", {
          accountId: account,
          ids: input,
          properties: [
            "id",
            ...(selection.includeRaw ? ["headers"] : []),
            ...selection.selectors.map((s) => s.property),
          ],
        }),
        failure,
      );
      if (
        wire.accountId !== account ||
        !partition(new Set(input), [...wire.list.map((r) => r.id), ...wire.notFound])
      )
        throw failure("invalidResponse");
      return {
        accountId: account,
        state: wire.state,
        notFound: wire.notFound,
        list: wire.list.map((row) => ({
          id: row.id,
          ...project(row, selection.unique, selection.includeRaw),
        })),
      };
    },
    parseMessageHeaders: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      blobIds: string[],
      selectors: HeaderSelector[],
      options: HeaderOptions = {},
    ): Promise<ParsedHeaders> => {
      const account = z.uuid().parse(accountId),
        input = z.array(opaqueId).max(100).parse(blobIds);
      const selection = prepare(session, selectors, options);
      const wire = read(
        wireParse,
        await request(actor, session, "Email/parse", {
          accountId: account,
          blobIds: input,
          properties: [
            "blobId",
            ...(selection.includeRaw ? ["headers"] : []),
            ...selection.selectors.map((s) => s.property),
          ],
        }),
        failure,
      );
      if (
        wire.accountId !== account ||
        !partition(new Set(input), [
          ...Object.keys(wire.parsed ?? {}),
          ...(wire.notParsable ?? []),
          ...(wire.notFound ?? []),
        ])
      )
        throw failure("invalidResponse");
      const order = new Map([...new Set(input)].map((id, index) => [id, index]));
      for (const rejected of [wire.notFound, wire.notParsable]) {
        let previous = -1;
        for (const id of rejected ?? []) {
          const position = order.get(id);
          if (position === undefined || position <= previous) throw failure("invalidResponse");
          previous = position;
        }
      }
      const parsed = Object.fromEntries(
        Object.entries(wire.parsed ?? {}).map(([id, row]) => {
          if (row.blobId !== id) throw failure("invalidResponse");
          return [id, { blobId: id, ...project(row, selection.unique, selection.includeRaw) }];
        }),
      );
      return {
        accountId: account,
        parsed: wire.parsed === null ? null : parsed,
        notParsable: wire.notParsable,
        notFound: wire.notFound,
      };
    },
  };
}
