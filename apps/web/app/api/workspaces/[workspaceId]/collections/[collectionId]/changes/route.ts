import { EngineError } from "@kurrier/engine";
import { WorkspaceError } from "@kurrier/workspaces";
import { z } from "zod";
import { davContext } from "@/lib/helpers/dav/context";
export async function GET(
  request: Request,
  context: { params: Promise<{ workspaceId: string; collectionId: string }> },
) {
  const { workspaceId, collectionId } = await context.params;
  if (!z.uuid().safeParse(collectionId).success || !z.uuid().safeParse(workspaceId).success)
    return new Response(null, { status: 404 });
  const state = new URL(request.url).searchParams.get("sinceState");
  if (!state || state.length > 2048) return new Response(null, { status: 400 });
  try {
    const { engine, actor } = await davContext(workspaceId);
    const result = await engine.dav.objects.changes(actor, collectionId, state);
    return Response.json(
      {
        changed: Boolean(result.changed.length || result.deleted.length || result.hasMoreChanges),
        state: result.newState,
      },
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
