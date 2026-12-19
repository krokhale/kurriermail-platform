import { z } from "zod";
import type { Actor, JmapResponse, JmapSession, Json, MethodCall } from "./types";

export type Call = (
  actor: Actor,
  session: JmapSession,
  calls: MethodCall[],
) => Promise<JmapResponse>;
export type Failure = (code: string, status?: number) => Error;

const safeCodes = new Set([
  "forbidden",
  "accountNotFound",
  "fromAccountNotFound",
  "accountReadOnly",
  "stateMismatch",
  "invalidRecipients",
  "noRecipients",
  "invalidEmail",
  "invalidProperties",
  "invalidArguments",
  "invalidData",
  "notFound",
  "tooLarge",
  "idempotencyConflict",
  "forbiddenFrom",
  "forbiddenMailFrom",
  "tooManyRecipients",
  "cannotCalculateChanges",
  "anchorNotFound",
  "unsupportedFilter",
  "unsupportedSort",
  "overQuota",
  "tooManyObjects",
  "tooManyIdentities",
  "requestTooLarge",
  "invalidReplyContext",
]);

export function methodError(failure: Failure, code: unknown): Error {
  if (code === "serverFail" || code === "serverUnavailable") return failure("unavailable", 503);
  return failure(typeof code === "string" && safeCodes.has(code) ? code : "rejected", 400);
}

export function read<T>(schema: z.ZodType<T>, value: unknown, failure: Failure): T {
  const parsed = schema.safeParse(value);
  if (!parsed.success) throw failure("invalidResponse");
  return parsed.data;
}

export const protocolId = z
  .string()
  .min(1)
  .max(255)
  .regex(/^[A-Za-z0-9_-]+$/);
// State strings stay opaque. This bound counts UTF-8 bytes without normalization.
export const opaqueState = z.string().refine((value) => Buffer.byteLength(value, "utf8") <= 2048);

export function completeItemPartition(
  requested: readonly string[],
  successful: string[],
  failed: string[],
) {
  const entries = [...successful, ...failed];
  return (
    entries.length === requested.length &&
    new Set(entries).size === entries.length &&
    entries.every((key) => requested.includes(key))
  );
}

// Typed Get facades use issued UUIDs; raw mail.call retains protocol Id syntax.
export const canonicalUuid = z.uuid().refine((value) => value === value.toLowerCase());
export const getIds = z
  .array(canonicalUuid)
  .max(100)
  .transform((ids) => [...new Set(ids)]);

export function bindGetResult<
  T extends { accountId: string; list: { id: string }[]; notFound: string[] },
>(result: T, accountId: string, ids: readonly string[] | null, failure: Failure): T {
  const outcomes = [...result.list.map((item) => item.id), ...result.notFound];
  const requested = ids === null ? null : new Set(ids);
  if (
    result.accountId !== accountId ||
    outcomes.length > 100 ||
    outcomes.some((id) => !canonicalUuid.safeParse(id).success) ||
    new Set(outcomes).size !== outcomes.length ||
    (requested === null
      ? result.notFound.length !== 0
      : outcomes.length !== requested.size || outcomes.some((id) => !requested.has(id)))
  )
    throw failure("invalidResponse");
  return result;
}

// Single-method helpers preserve method-level failures, including HTTP 200 errors.
// No helper retries a write or exposes untrusted diagnostic descriptions.
export function createMethodCaller(call: Call, failure: Failure) {
  return async (actor: Actor, session: JmapSession, name: string, args: Record<string, Json>) => {
    let result: JmapResponse;
    try {
      result = await call(actor, session, [[name, args, "request"]]);
    } catch (error) {
      if (error instanceof z.ZodError) throw failure("invalidResponse");
      throw error;
    }
    return methodResult(result, name, "request", failure);
  };
}

export function methodResult(result: JmapResponse, name: string, callId: string, failure: Failure) {
  // Submission may append an implicit Email/set with the same call ID. The
  // first response belongs to the requested operation (RFC8621 section 7.5).
  const response = result.methodResponses.find((entry) => entry[2] === callId);
  if (!response) throw failure("invalidResponse");
  if (response[0] === "error") throw methodError(failure, response[1].type);
  if (response[0] !== name) throw failure("invalidResponse");
  return response[1];
}
