import "server-only";
import { WorkspaceError } from "@kurrier/workspaces";
import { currentUser } from "../auth/session";
import { engineClient } from "../engine/client";
import { workspaceServices } from "../workspaces";
export async function hostingContext(workspaceId: string, admin = true) {
  const user = await currentUser();
  if (!user) throw new WorkspaceError("forbidden");
  const context = await workspaceServices().membership(user.id, workspaceId);
  if (admin && context.member.role === "member") throw new WorkspaceError("forbidden");
  if (
    context.workspace.subscription !== "active" ||
    !context.workspace.engineTenantId ||
    context.member.engineGeneration !== context.member.generation
  )
    throw new WorkspaceError("invalid");
  return {
    user,
    ...context,
    tenantId: context.workspace.engineTenantId,
    engine: await engineClient(),
  };
}
