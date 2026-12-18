import { hasLocale } from "@kurrier/i18n";
import { cookies } from "next/headers";
import { NextResponse } from "next/server";
import { authClient } from "@/lib/helpers/auth/client";
import { flowCookie, sealFlow } from "@/lib/helpers/auth/flow";
import { settings } from "@/lib/helpers/config";
export async function GET(
  _request: Request,
  context: { params: Promise<{ intent: string; locale: string }> },
) {
  const { intent, locale } = await context.params;
  if (!hasLocale(locale) || !["sign-in", "sign-up"].includes(intent))
    return new Response(null, { status: 404 });
  try {
    const { url, flow } = await authClient().begin(locale, intent === "sign-up");
    (await cookies()).set(flowCookie, await sealFlow(flow), {
      httpOnly: true,
      secure: new URL(settings().KURRIER_WEB_ORIGIN).protocol === "https:",
      sameSite: "lax",
      path: "/api/auth",
      maxAge: 600,
    });
    return NextResponse.redirect(url, {
      headers: { "Cache-Control": "no-store", "Referrer-Policy": "no-referrer" },
    });
  } catch {
    return new Response("Authentication is temporarily unavailable.", {
      status: 503,
      headers: { "Cache-Control": "no-store" },
    });
  }
}
