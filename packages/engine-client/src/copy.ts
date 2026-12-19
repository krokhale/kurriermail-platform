import { z } from "zod";
import { type Call, type Failure, methodError, read } from "./method";
import type { Actor, JmapSession } from "./types";

const id = z.uuid();
const state = z.string().max(2048);
const creationId = z
  .string()
  .min(1)
  .max(255)
  .regex(/^[A-Za-z0-9_-]+$/);
const memberships = z.record(id, z.literal(true)).refine((value) => Object.keys(value).length > 0);
const keyword = z
  .string()
  .min(1)
  .max(128)
  .refine((value) =>
    Array.from(value).every((char) => {
      const code = char.charCodeAt(0);
      return code >= 33 && code <= 126 && !'(){%*"\\]'.includes(char);
    }),
  );
const keywords = z
  .record(keyword, z.literal(true))
  .refine((value) => Object.keys(value).length <= 64);
const receivedAt = z.iso
  .datetime()
  .max(40)
  .refine((value) => {
    const fraction = /\.(\d+)Z$/.exec(value)?.[1];
    // Inspect the original digits before any parser can discard precision.
    // Copy retains its existing nonzero-fraction policy; import differs.
    return !fraction || (/[1-9]/.test(fraction) && !/[1-9]/.test(fraction.slice(6)));
  });
const input = z
  .object({
    fromAccountId: id,
    accountId: id,
    mutationId: id,
    ifFromInState: state.nullable().optional(),
    ifInState: state.nullable().optional(),
    create: z
      .record(
        creationId,
        z
          .object({
            id,
            mailboxIds: memberships,
            keywords: keywords.optional(),
            receivedAt: receivedAt.optional(),
          })
          .strict(),
      )
      .refine((value) => Object.keys(value).length <= 100),
    onSuccessDestroyOriginal: z.boolean().optional(),
    destroyFromIfInState: state.nullable().optional(),
  })
  .strict()
  .superRefine((value, context) => {
    if (value.fromAccountId === value.accountId)
      context.addIssue({
        code: "custom",
        path: ["accountId"],
        message: "Copy requires different accounts",
      });
    if (value.onSuccessDestroyOriginal && !value.destroyFromIfInState)
      context.addIssue({
        code: "custom",
        path: ["destroyFromIfInState"],
        message: "Move intents require a frozen source state",
      });
  });
const copiedEmail = z.object({
  id,
  blobId: z.string().min(1).max(255),
  threadId: id,
  size: z.number().int().nonnegative(),
});
const itemError = z.discriminatedUnion("type", [
  z.object({ type: z.literal("notFound") }),
  z.object({
    type: z.literal("invalidProperties"),
    properties: z.array(z.string().min(1).max(256)).min(1).max(100),
  }),
]);
const copyResponse = z.object({
  fromAccountId: id,
  accountId: id,
  oldState: state.nullable(),
  newState: state,
  created: z.record(creationId, copiedEmail).nullable(),
  notCreated: z.record(creationId, itemError).nullable(),
});
const primaryError = z.object({
  type: z.enum([
    "invalidArguments",
    "accountNotFound",
    "fromAccountNotFound",
    "forbidden",
    "stateMismatch",
    "idempotencyConflict",
    "serverFail",
  ]),
});
const cleanupError = z.object({
  type: z.enum(["accountNotFound", "forbidden", "stateMismatch", "serverFail"]),
});
const cleanupResponse = z.object({
  accountId: id,
  oldState: state.nullable(),
  newState: state,
  created: z.null(),
  notCreated: z.null(),
  updated: z.null(),
  notUpdated: z.null(),
  destroyed: z.array(id).nullable(),
  notDestroyed: z.record(id, z.object({ type: z.enum(["notFound", "forbidden"]) })).nullable(),
});
const cleanupOutcome = z.discriminatedUnion("method", [
  z.object({ method: z.literal("Email/set"), result: cleanupResponse }),
  z.object({ method: z.literal("error"), error: cleanupError }),
]);
const outcome = z.object({ copy: copyResponse, cleanup: cleanupOutcome.nullable() });
export type CopyInput = z.input<typeof input>;
export type CopyResponse = z.infer<typeof copyResponse>;
export type CopyCleanup = z.infer<typeof cleanupOutcome>;
export type CopyOutcome = z.infer<typeof outcome>;

function completePartition(expected: Set<string>, success: string[], failure: string[]) {
  const combined = [...success, ...failure];
  return (
    new Set(combined).size === combined.length &&
    combined.length === expected.size &&
    combined.every((id) => expected.has(id))
  );
}

export function createCopyClient(call: Call, failure: Failure) {
  return {
    // The caller owns the frozen intent. This function never invents a mutation
    // UUID, refreshes state guards, resolves display metadata or retries a write.
    copyMessages: async (
      actor: Actor,
      session: JmapSession,
      value: CopyInput,
    ): Promise<CopyOutcome> => {
      const { mutationId, ...request } = input.parse(value);
      const result = await call(actor, session, [
        ["Email/copy", { ...request, kurrierClientMutationId: mutationId }, "copy"],
      ]);
      const responses = result.methodResponses;
      const first = responses[0];
      if (first?.[2] !== "copy" || responses.some((r) => r[2] !== "copy"))
        throw failure("invalidResponse");
      if (first[0] === "error") {
        if (responses.length !== 1) throw failure("invalidResponse");
        throw methodError(failure, read(primaryError, first[1], failure).type);
      }
      if (first[0] !== "Email/copy") throw failure("invalidResponse");
      const copy = read(copyResponse, first[1], failure);
      if (copy.fromAccountId !== request.fromAccountId || copy.accountId !== request.accountId)
        throw failure("invalidResponse");
      const successfulKeys = Object.keys(copy.created ?? {}),
        failedKeys = Object.keys(copy.notCreated ?? {});
      if (!completePartition(new Set(Object.keys(request.create)), successfulKeys, failedKeys))
        throw failure("invalidResponse");
      const createdIds = Object.values(copy.created ?? {}).map((email) => email.id);
      if (
        new Set(createdIds).size !== createdIds.length ||
        successfulKeys.some((key) => copy.created?.[key]?.id === request.create[key]?.id)
      )
        throw failure("invalidResponse");
      const originals = new Set<string>();
      for (const key of successfulKeys) {
        const original = request.create[key];
        if (!original) throw failure("invalidResponse");
        originals.add(original.id);
      }
      if (createdIds.some((id) => originals.has(id))) throw failure("invalidResponse");
      const cleanupExpected = request.onSuccessDestroyOriginal === true && originals.size > 0;
      let cleanup: CopyCleanup | null = null;
      if (!cleanupExpected) {
        if (responses.length !== 1) throw failure("invalidResponse");
      } else {
        const secondary = responses[1];
        if (responses.length !== 2 || !secondary) throw failure("invalidResponse");
        if (secondary[0] === "error")
          cleanup = { method: "error", error: read(cleanupError, secondary[1], failure) };
        else if (secondary[0] === "Email/set") {
          const response = read(cleanupResponse, secondary[1], failure);
          if (
            response.accountId !== request.fromAccountId ||
            !completePartition(
              originals,
              response.destroyed ?? [],
              Object.keys(response.notDestroyed ?? {}),
            )
          )
            throw failure("invalidResponse");
          cleanup = { method: "Email/set", result: response };
        } else throw failure("invalidResponse");
      }
      return { copy, cleanup };
    },
  };
}
