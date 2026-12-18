import "server-only";
import { WorkspaceError } from "@kurrier/workspaces";
import { defineEvents, observeOperation, webLogging, z } from "./logging/server";

const completions = defineEvents({
  "workspace.operation.completed": z
    .object({
      durationMs: z.number().finite().nonnegative(),
      outcome: z.enum(["succeeded", "rejected", "failed"]),
      code: z.enum([
        "committed",
        "invalid",
        "forbidden",
        "invitationUnavailable",
        "ownerProtected",
        "unavailable",
      ]),
    })
    .strict(),
});
export async function observeWorkspace<T>(operation: string, work: () => Promise<T>): Promise<T> {
  const runtime = webLogging();
  if (!runtime) return work();
  return observeOperation(
    runtime,
    {
      operation,
      events: completions,
      event: "workspace.operation.completed",
      classifyResult: () => ({ level: "info", data: { outcome: "succeeded", code: "committed" } }),
      classifyError: (error) =>
        error instanceof WorkspaceError
          ? { level: "info", data: { outcome: "rejected", code: error.code } }
          : { level: "error", data: { outcome: "failed", code: "unavailable" } },
    },
    work,
  );
}
