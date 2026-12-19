import { AuthClientError } from "@kurrier/auth-client";
import { hasLocale } from "@kurrier/i18n";
import { cookies } from "next/headers";
import { NextResponse } from "next/server";
import { authClient } from "@/lib/helpers/auth/client";
import { observeSignIn } from "@/lib/helpers/auth/events";
import { flowCookie, openFlow } from "@/lib/helpers/auth/flow";
import { establishSession } from "@/lib/helpers/auth/session";
import { settings } from "@/lib/helpers/config";
export async function GET(request: Request) {
  const jar = await cookies();
  const sealed = jar.get(flowCookie)?.value;
  jar.set(flowCookie, "", { httpOnly: true, path: "/api/auth", maxAge: 0 });
  try {
    if (!sealed) throw new AuthClientError("AUTH_FLOW_MISSING");
    const identity = await observeSignIn(async () => {
      const callback = new URL("/api/auth/callback", settings().KURRIER_WEB_ORIGIN);
      if (request.headers.get("host") !== callback.host)
        throw new AuthClientError("AUTH_CALLBACK_ORIGIN");
      callback.search = new URL(request.url).search;
      const identity = await authClient().complete(callback, await openFlow(sealed));
      await establishSession(identity);
      return identity;
    });
    const locale = hasLocale(identity.locale) ? identity.locale : "en";
    return NextResponse.redirect(new URL(`/${locale}/workspaces`, settings().KURRIER_WEB_ORIGIN), {
      headers: { "Cache-Control": "no-store", "Referrer-Policy": "no-referrer" },
    });
  } catch {
    return new Response("Sign-in could not be verified. Return to Kurrier Mail and try again.", {
      status: 400,
      headers: { "Cache-Control": "no-store", "Referrer-Policy": "no-referrer" },
    });
  }
}
