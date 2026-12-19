import type { JmapSession } from "@kurrier/engine";
import { cookies } from "next/headers";
import { z } from "zod";
import { sessionCookie, sessionUser } from "@/lib/helpers/auth/session";
import { engineClient } from "@/lib/helpers/engine/client";
import { workspaceServices } from "@/lib/helpers/workspaces";

export async function GET(request: Request, context: { params: Promise<{ workspaceId: string }> }) {
  const { workspaceId } = await context.params;
  if (!z.uuid().safeParse(workspaceId).success) return new Response(null, { status: 404 });
  const sessionToken = (await cookies()).get(sessionCookie)?.value;
  async function authorized() {
    const user = await sessionUser(sessionToken);
    if (!user) return null;
    try {
      const { workspace, member } = await workspaceServices().membership(user.id, workspaceId);
      if (
        workspace.subscription !== "active" ||
        !workspace.engineTenantId ||
        member.engineGeneration !== member.generation
      )
        return null;
      return {
        authIssuer: user.authIssuer,
        authSubject: user.authSubject,
        tenantId: workspace.engineTenantId,
      };
    } catch {
      return null;
    }
  }
  const actor = await authorized();
  if (!actor) return new Response(null, { status: 403 });
  const engine = await engineClient();
  let session: JmapSession;
  try {
    session = await engine.mail.session(actor);
  } catch {
    return new Response(null, { status: 503 });
  }

  const abort = new AbortController();
  const disconnected = () => abort.abort();
  request.signal.addEventListener("abort", disconnected, { once: true });
  if (request.signal.aborted) abort.abort();
  // Reconnect verifies the product session and mints a fresh delegated assertion.
  const deadline = setTimeout(disconnected, 55_000);
  const checkAccess = setInterval(() => {
    void authorized()
      .then((current) => {
        if (!current || current.tenantId !== actor.tenantId) abort.abort();
      })
      .catch(disconnected);
  }, 5_000);
  const iterator = engine.mail.subscribe(actor, session, abort.signal);
  const encoder = new TextEncoder();
  let closed = false;
  function cleanup() {
    abort.abort();
    clearTimeout(deadline);
    clearInterval(checkAccess);
    request.signal.removeEventListener("abort", disconnected);
  }
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      controller.enqueue(encoder.encode("retry: 5000\n\n"));
    },
    async pull(controller) {
      try {
        const result = await iterator.next();
        if (!result.done) {
          // Only a change hint crosses into the browser. React server reads
          // canonical JMAP state again, including after an initial/reconnect hint.
          controller.enqueue(encoder.encode("event: change\ndata: {}\n\n"));
          return;
        }
      } catch {
        /* Reconnection rechecks access; private engine diagnostics stay server-side. */
      }
      if (!closed) {
        closed = true;
        cleanup();
        controller.close();
      }
    },
    async cancel() {
      closed = true;
      cleanup();
      await iterator.return(undefined);
    },
  });
  return new Response(body, {
    headers: {
      "Content-Type": "text/event-stream",
      "Cache-Control": "no-store",
      "X-Accel-Buffering": "no",
      "X-Content-Type-Options": "nosniff",
    },
  });
}
