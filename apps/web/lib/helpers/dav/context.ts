import "server-only";
import type { Actor } from "@kurrier/engine";
import { hostingContext } from "../hosting/context";
export async function davContext(workspaceId: string) {
  const context = await hostingContext(workspaceId, false);
  const actor: Actor = {
    authIssuer: context.user.authIssuer,
    authSubject: context.user.authSubject,
    tenantId: context.tenantId,
  };
  return { ...context, actor };
}
