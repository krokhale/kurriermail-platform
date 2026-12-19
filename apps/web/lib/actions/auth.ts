"use server";
import { randomBytes } from "node:crypto";
import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { authClient } from "../helpers/auth/client";
import { logoutCookie, sealLogout } from "../helpers/auth/flow";
import { destroySession } from "../helpers/auth/session";
import { settings } from "../helpers/config";
export async function signOut() {
  await destroySession();
  const state = randomBytes(32).toString("base64url");
  let url: string;
  try {
    url = await authClient().logoutUrl(state);
  } catch {
    redirect("/en");
  }
  (await cookies()).set(logoutCookie, await sealLogout(state), {
    httpOnly: true,
    secure: new URL(settings().KURRIER_WEB_ORIGIN).protocol === "https:",
    sameSite: "lax",
    path: "/api/auth",
    maxAge: 600,
  });
  redirect(url);
}
