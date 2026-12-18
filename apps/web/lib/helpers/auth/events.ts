import "server-only";
import { AuthClientError } from "@kurrier/auth-client";
import { z } from "zod";
import { defineEvents, observeOperation, webLogging } from "../logging/server";

const events = defineEvents({
  "auth.sign_in.completed": z
    .object({
      durationMs: z.number().finite().nonnegative(),
      outcome: z.enum(["succeeded", "rejected", "failed"]),
      code: z.enum(["verified", "invalid_response", "unavailable"]),
    })
    .strict(),
});
export async function observeSignIn<T>(work: () => Promise<T>): Promise<T> {
  const runtime = webLogging();
  if (!runtime) return work();
  return observeOperation(
    runtime,
    {
      operation: "auth.sign_in",
      events,
      event: "auth.sign_in.completed",
      classifyResult: () => ({ level: "info", data: { outcome: "succeeded", code: "verified" } }),
      classifyError: (error) =>
        error instanceof AuthClientError && !error.code.includes("UNAVAILABLE")
          ? { level: "info", data: { outcome: "rejected", code: "invalid_response" } }
          : { level: "error", data: { outcome: "failed", code: "unavailable" } },
    },
    work,
  );
}
