import { EngineError } from "@kurrier/engine";
import { WorkspaceError } from "@kurrier/workspaces";
import { z } from "zod";
import { attachmentFilename } from "@/lib/helpers/mail/attachment";
import { mailContext } from "@/lib/helpers/mail/context";

const headers = { "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff" };
export async function GET(
  _request: Request,
  context: {
    params: Promise<{ workspaceId: string; accountId: string; emailId: string; blobId: string }>;
  },
) {
  const { workspaceId, accountId, emailId, blobId } = await context.params;
  if (
    ![workspaceId, accountId, emailId].every((value) => z.uuid().safeParse(value).success) ||
    !z
      .string()
      .min(1)
      .max(255)
      .regex(/^[A-Za-z0-9_-]+$/)
      .safeParse(blobId).success
  )
    return new Response(null, { status: 404, headers });
  try {
    const { engine, actor, session } = await mailContext(workspaceId);
    const result = await engine.mail.getMessages(actor, session, accountId, [emailId]);
    const email = result.list.find((value) => value.id === emailId);
    const part = email?.attachments.find((value) => value.blobId === blobId);
    if (!part) return new Response(null, { status: 404, headers });
    const response = await engine.mail.downloadPart(actor, session, accountId, blobId, {
      name: attachmentFilename(part.name),
      type: part.type || "application/octet-stream",
    });
    const disposition = response.headers.get("content-disposition");
    const type = response.headers.get("content-type");
    if (!disposition?.startsWith("attachment;") || !type) {
      await response.body?.cancel();
      return new Response(null, { status: 503, headers });
    }
    return new Response(response.body, {
      headers: { ...headers, "Content-Type": type, "Content-Disposition": disposition },
    });
  } catch (error) {
    const denied =
      error instanceof WorkspaceError ||
      (error instanceof EngineError &&
        ([401, 403].includes(error.status) ||
          ["accountNotFound", "forbidden"].includes(error.code)));
    const missing =
      error instanceof EngineError && (error.status === 404 || error.code === "notFound");
    return new Response(null, { status: denied ? 403 : missing ? 404 : 503, headers });
  }
}
