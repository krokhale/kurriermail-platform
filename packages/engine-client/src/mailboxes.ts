import { z } from "zod";
import { type Call, createMethodCaller, type Failure, read } from "./method";
import type { Actor, JmapSession } from "./types";

const id = z.uuid();
const state = z.string().min(1).max(2048);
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
