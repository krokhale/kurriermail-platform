import { cookies } from "next/headers";
import { NextResponse } from "next/server";
import { logoutCookie, verifyLogout } from "@/lib/helpers/auth/flow";
import { settings } from "@/lib/helpers/config";
export async function GET(request: Request) {
  const jar = await cookies();
  const sealed = jar.get(logoutCookie)?.value;
  jar.set(logoutCookie, "", { httpOnly: true, path: "/api/auth", maxAge: 0 });
  try {
    if (!sealed || !(await verifyLogout(sealed, new URL(request.url).searchParams.get("state"))))
      throw Error();
    return NextResponse.redirect(new URL("/en", settings().KURRIER_WEB_ORIGIN), {
      headers: { "Cache-Control": "no-store", "Referrer-Policy": "no-referrer" },
    });
  } catch {
    return new Response("Sign-out confirmation could not be verified.", {
      status: 400,
      headers: { "Cache-Control": "no-store", "Referrer-Policy": "no-referrer" },
    });
  }
}
