import "server-only";
import { EngineError } from "@kurrier/engine";
import { defineEvents, observeOperation, webLogging, z } from "../logging/server";

const events = defineEvents({
  "dav.operation.completed": z
    .object({
      durationMs: z.number().finite().nonnegative(),
      outcome: z.enum(["succeeded", "rejected", "failed"]),
      code: z.enum(["committed", "forbidden", "conflict", "invalid", "unsupported", "unavailable"]),
    })
    .strict(),
});
export function observeDav<T>(
  operation:
    | "collection.create"
    | "contact.save"
    | "contact.delete"
    | "calendar.event.save"
    | "calendar.event.delete",
  work: () => Promise<T>,
) {
  const runtime = webLogging();
  if (!runtime) return work();
  return observeOperation(
    runtime,
    {
      operation,
      events,
      event: "dav.operation.completed",
      classifyResult: () => ({ level: "info", data: { outcome: "succeeded", code: "committed" } }),
      classifyError: (error) => {
        if (error instanceof EngineError && error.status >= 400 && error.status < 500)
          return {
            level: "info",
            data: {
              outcome: "rejected",
              code:
                error.code === "preconditionFailed"
                  ? "conflict"
                  : error.code === "forbidden"
                    ? "forbidden"
                    : error.code === "unsupportedEdit"
                      ? "unsupported"
                      : "invalid",
            },
          };
        return { level: "error", data: { outcome: "failed", code: "unavailable" } };
      },
    },
    work,
  );
}
