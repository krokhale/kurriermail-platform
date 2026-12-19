import "server-only";
import { hostingContext } from "../hosting/context";
export async function mailContext(workspaceId: string) {
  const context = await hostingContext(workspaceId, false);
  const actor = {
    authIssuer: context.user.authIssuer,
    authSubject: context.user.authSubject,
    tenantId: context.tenantId,
  };
  return { ...context, actor, session: await context.engine.mail.session(actor) };
}
