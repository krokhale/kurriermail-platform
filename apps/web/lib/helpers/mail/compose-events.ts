import "server-only";
import { EngineError } from "@kurrier/engine";
import { defineEvents, observeOperation, webLogging, z } from "../logging/server";
const events = defineEvents({
  "mail.compose.completed": z
    .object({
      durationMs: z.number().finite().nonnegative(),
      outcome: z.enum(["succeeded", "rejected", "failed"]),
      code: z.enum(["committed", "denied", "invalid", "unavailable"]),
    })
    .strict(),
});
export function observeCompose<T>(
  operation: "mail.draft.save" | "mail.submission.enqueue",
  work: () => Promise<T>,
) {
  const runtime = webLogging();
  return runtime
    ? observeOperation(
        runtime,
        {
          operation,
          events,
          event: "mail.compose.completed",
          classifyResult: () => ({
            level: "info",
            data: { outcome: "succeeded", code: "committed" },
          }),
          classifyError: (error) =>
            error instanceof EngineError && error.status >= 400 && error.status < 500
              ? {
                  level: "info",
                  data: {
                    outcome: "rejected",
                    code: error.code === "forbidden" ? "denied" : "invalid",
                  },
                }
              : { level: "error", data: { outcome: "failed", code: "unavailable" } },
        },
        work,
      )
    : work();
}
