import { hasLocale, preferredLocale } from "@kurrier/i18n";
import { type NextRequest, NextResponse } from "next/server";
export function proxy(request: NextRequest) {
  if (hasLocale(request.nextUrl.pathname.split("/")[1])) return NextResponse.next();
  const url = request.nextUrl.clone();
  url.pathname = `/${preferredLocale(request.headers.get("accept-language"))}${url.pathname === "/" ? "" : url.pathname}`;
  return NextResponse.redirect(url);
}
export const config = { matcher: ["/((?!api|_next|.*\\..*).*)"] };
