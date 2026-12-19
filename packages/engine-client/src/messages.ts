import { z } from "zod";
import { type Call, createMethodCaller, type Failure, read } from "./method";
import type { Actor, JmapSession } from "./types";

const uuid = z.uuid();
const id = uuid.refine((value) => value === value.toLowerCase());
const state = z.string().min(1).max(2048);
// Match the engine's bounded IMAP Atom keyword policy. Slash and tilde are
// valid keyword data, and must be escaped when used in a JSON Pointer path.
const keyword = z
  .string()
  .min(1)
  .max(128)
  .regex(/^[\x21-\x7e]+$/)
  .refine((value) => !/[(){%*"\\\]]/.test(value));
const keywords = z
  .record(keyword, z.literal(true))
  .refine((value) => Object.keys(value).length <= 64);
const mailboxes = z
  .record(uuid, z.literal(true))
  .refine((value) => Object.keys(value).length >= 1 && Object.keys(value).length <= 100);

function component(path: string) {
  if (!path || /\/|~(?![01])/.test(path)) return null;
  return path.replace(/~1/g, "/").replace(/~0/g, "~");
}

export const messagePatch = z
  .record(z.string(), z.union([z.record(z.string(), z.literal(true)), z.literal(true), z.null()]))
  .superRefine((value, context) => {
    for (const [path, entry] of Object.entries(value)) {
      const root = path === "keywords" || path === "mailboxIds";
      const prefix = path.startsWith("keywords/") ? "keywords" : "mailboxIds";
      const key =
        !root && path.startsWith(`${prefix}/`) ? component(path.slice(prefix.length + 1)) : null;
      const valid = root
        ? (path === "keywords" ? keywords : mailboxes).safeParse(entry).success &&
          !Object.keys(value).some((other) => other.startsWith(`${path}/`))
        : key !== null &&
          (prefix === "keywords" ? keyword : uuid).safeParse(key).success &&
          (entry === true || entry === null);
      if (!valid)
        context.addIssue({ code: "custom", path: [path], message: "Unsupported message patch" });
    }
  });

const input = z
  .object({
    ifInState: state,
    update: z.record(id, messagePatch).default({}),
    destroy: z.array(id).default([]),
  })
  .strict()
  .superRefine((value, context) => {
    if (Object.keys(value.update).length + value.destroy.length > 100)
      context.addIssue({ code: "custom", message: "At most 100 message operations are supported" });
    if (
      new Set(value.destroy).size !== value.destroy.length ||
      value.destroy.some((key) => Object.hasOwn(value.update, key))
    )
      context.addIssue({
        code: "custom",
        path: ["destroy"],
        message: "Message operations must not overlap",
      });
  });
const itemError = z.object({
  type: z.enum([
    "notFound",
    "forbidden",
    "invalidProperties",
    "invalidPatch",
    "willDestroy",
    "overQuota",
    "tooLarge",
    "rateLimit",
    "serverFail",
  ]),
  properties: z
    .array(z.string().regex(/^(keywords|mailboxIds)(\/[^\r\n]{1,256})?$/))
    .max(100)
    .optional(),
});
const response = z.object({
  accountId: id,
  oldState: state.nullable(),
  newState: state,
  // A method that did not request creation cannot legitimately create anything.
  created: z.record(z.string(), z.never()).nullable().optional(),
  notCreated: z.record(z.string(), z.never()).nullable().optional(),
  updated: z.record(id, z.null()).nullable(),
  notUpdated: z.record(id, itemError).nullable(),
  destroyed: z.array(id).nullable(),
  notDestroyed: z.record(id, itemError).nullable(),
});
export type MessageSetInput = z.input<typeof input>;
export type MessageSetResult = z.infer<typeof response>;

function partition(requested: string[], successful: string[], failed: string[]) {
  const entries = [...successful, ...failed];
  return (
    entries.length === requested.length &&
    new Set(entries).size === entries.length &&
    entries.every((key) => requested.includes(key))
  );
}

export function createMessageMutationClient(call: Call, failure: Failure) {
  const method = createMethodCaller(call, failure);
  return {
    setMessages: async (
      actor: Actor,
      session: JmapSession,
      accountId: string,
      values: MessageSetInput,
    ) => {
      const account = id.parse(accountId),
        value = input.parse(values);
      const result = read(
        response,
        await method(actor, session, "Email/set", {
          accountId: account,
          ...value,
        }),
        failure,
      );
      if (
        result.accountId !== account ||
        !partition(
          Object.keys(value.update),
          Object.keys(result.updated ?? {}),
          Object.keys(result.notUpdated ?? {}),
        ) ||
        !partition(value.destroy, result.destroyed ?? [], Object.keys(result.notDestroyed ?? {}))
      )
        throw failure("invalidResponse");
      return result;
    },
  };
}
