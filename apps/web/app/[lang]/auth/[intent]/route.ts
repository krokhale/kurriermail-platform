import { hasLocale } from "@kurrier/i18n";
import { NextResponse } from "next/server";
import { settings } from "@/lib/helpers/config";
export async function GET(
  _request: Request,
  context: { params: Promise<{ lang: string; intent: string }> },
) {
  const { lang, intent } = await context.params;
  if (!hasLocale(lang) || !["sign-in", "sign-up"].includes(intent))
    return new Response(null, { status: 404 });
  return NextResponse.redirect(
    new URL(`/api/auth/start/${intent}/${lang}`, settings().KURRIER_WEB_ORIGIN),
  );
}
