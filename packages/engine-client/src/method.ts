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
