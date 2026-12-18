"use server";
import { EngineError } from "@kurrier/engine";
import { revalidatePath } from "next/cache";
import { z } from "zod";
import { hostingContext } from "../helpers/hosting/context";
import { defineEvents, observeOperation, webLogging } from "../helpers/logging/server";
import { listMailboxes, method } from "../helpers/mail/data";

const events = defineEvents({
  "mail.mutation.completed": z
    .object({
      durationMs: z.number().finite().nonnegative(),
      outcome: z.enum(["succeeded", "rejected", "failed"]),
      code: z.enum(["committed", "forbidden", "conflict", "unavailable"]),
    })
    .strict(),
});
export async function mutateMessage(
  workspaceId: string,
  accountId: string,
  emailId: string,
  action: "read" | "unread" | "star" | "unstar" | "trash" | "restore",
): Promise<{ success: boolean }> {
  const work = async () => {
    z.uuid().parse(accountId);
    z.uuid().parse(emailId);
    z.enum(["read", "unread", "star", "unstar", "trash", "restore"]).parse(action);
    const context = await hostingContext(workspaceId, false);
    const actor = {
      authIssuer: context.user.authIssuer,
      authSubject: context.user.authSubject,
      tenantId: context.tenantId,
    };
    const session = await context.engine.mail.session(actor);
    const read = z
      .object({
        state: z.string(),
        list: z.array(z.object({ id: z.string(), keywords: z.record(z.string(), z.boolean()) })),
      })
      .parse(
        await method(context.engine, actor, session, "Email/get", {
          accountId,
          ids: [emailId],
          properties: ["id", "keywords"],
        }),
      );
    if (!read.list[0]) throw new EngineError("notFound", 404);
    const keywords = { ...read.list[0].keywords };
    let patch: { mailboxIds: Record<string, boolean> } | { keywords: Record<string, boolean> };
    if (action === "trash" || action === "restore") {
      const destination = (await listMailboxes(context.engine, actor, session, accountId)).find(
        (folder) => folder.role === (action === "trash" ? "trash" : "inbox"),
      );
      if (!destination) throw new EngineError("unavailable");
      patch = { mailboxIds: { [destination.id]: true } };
    } else {
      const keyword = action === "read" || action === "unread" ? "$seen" : "$flagged";
      if (action === "read" || action === "star") keywords[keyword] = true;
      else delete keywords[keyword];
      patch = { keywords };
    }
    const result = z.object({ updated: z.record(z.string(), z.unknown()).optional() }).parse(
      await method(context.engine, actor, session, "Email/set", {
        accountId,
        ifInState: read.state,
        update: { [emailId]: patch },
      }),
    );
    if (!result.updated || !(emailId in result.updated)) throw new EngineError("conflict", 409);
    return { success: true };
  };
  const runtime = webLogging();
  let result: { success: boolean };
  try {
    result = runtime
      ? await observeOperation(
          runtime,
          {
            operation: "mail.message.mutate",
            events,
            event: "mail.mutation.completed",
            classifyResult: () => ({
              level: "info",
              data: { outcome: "succeeded", code: "committed" },
            }),
            classifyError: (error) =>
              error instanceof EngineError && ["forbidden", "conflict"].includes(error.code)
                ? {
                    level: "info",
                    data: {
                      outcome: "rejected",
                      code: error.code === "forbidden" ? "forbidden" : "conflict",
                    },
                  }
                : { level: "error", data: { outcome: "failed", code: "unavailable" } },
          },
          work,
        )
      : await work();
  } catch {
    return { success: false };
  }
  revalidatePath(`/en/w/${workspaceId}/dashboard/mail`, "layout");
  return result;
}
