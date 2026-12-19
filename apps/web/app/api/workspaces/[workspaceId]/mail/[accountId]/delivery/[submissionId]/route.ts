import { EngineError } from "@kurrier/engine";
import { deliveryProgressSchema } from "@kurrier/engine/types";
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
      {
        status: submission.kurrierDelivery.status,
        delivery: deliveryProgressSchema.parse(submission.kurrierDelivery),
      },
      { headers: { "Cache-Control": "no-store" } },
    );
  } catch (error) {
    const denied =
      error instanceof WorkspaceError ||
      (error instanceof EngineError &&
        ([401, 403, 404].includes(error.status) ||
          ["accountNotFound", "forbidden", "notFound"].includes(error.code)));
    return new Response(null, {
      status: denied ? 403 : 503,
      headers: { "Cache-Control": "no-store" },
    });
  }
}
