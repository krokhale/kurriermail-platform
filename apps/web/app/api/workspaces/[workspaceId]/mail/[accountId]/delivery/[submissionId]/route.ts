import { EngineError } from "@kurrier/engine";
import { WorkspaceError } from "@kurrier/workspaces";
import { z } from "zod";
import { mailContext } from "@/lib/helpers/mail/context";
export async function GET(
  _request: Request,
  context: { params: Promise<{ workspaceId: string; accountId: string; submissionId: string }> },
) {
  const { workspaceId, accountId, submissionId } = await context.params;
  if (![workspaceId, accountId, submissionId].every((value) => z.uuid().safeParse(value).success))
    return new Response(null, { status: 404 });
  try {
    const { engine, actor, session } = await mailContext(workspaceId);
    const submission = await engine.mail.submission(actor, session, accountId, submissionId);
    return Response.json(
      { status: submission.kurrierDelivery.status },
      { headers: { "Cache-Control": "no-store" } },
    );
  } catch (error) {
    const denied =
      error instanceof WorkspaceError ||
      (error instanceof EngineError && [401, 403, 404].includes(error.status));
    return new Response(null, {
      status: denied ? 403 : 503,
      headers: { "Cache-Control": "no-store" },
    });
  }
}
