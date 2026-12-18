import "server-only";
import { createHash, randomBytes } from "node:crypto";
import { users, webSessions } from "@kurrier/db/schema";
import { and, eq, gt } from "drizzle-orm";
import { io } from "next/cache";
import { cookies } from "next/headers";
import { settings } from "../config";
import { productDatabase } from "../database";
export const sessionCookie = "kurriermail.session";
export const hashToken = (token: string) => createHash("sha256").update(token).digest("hex");
export async function currentUser() {
  const value = (await cookies()).get(sessionCookie)?.value;
  await io();
  return sessionUser(value);
}
export async function sessionUser(value: string | undefined) {
  if (!value || !/^[A-Za-z0-9_-]{43}$/.test(value)) return null;
  const [row] = await productDatabase()
    .select({ user: users })
    .from(webSessions)
    .innerJoin(users, eq(users.id, webSessions.userId))
    .where(and(eq(webSessions.tokenHash, hashToken(value)), gt(webSessions.expiresAt, new Date())))
    .limit(1);
  return row?.user ?? null;
}
export async function establishSession(identity: {
  authIssuer: string;
  authSubject: string;
  email: string;
  name: string;
}) {
  const token = randomBytes(32).toString("base64url");
  const expires = new Date(Date.now() + 8 * 60 * 60 * 1000);
  await productDatabase().transaction(async (tx) => {
    const [user] = await tx
      .insert(users)
      .values(identity)
      .onConflictDoUpdate({
        target: [users.authIssuer, users.authSubject],
        set: { email: identity.email, name: identity.name },
      })
      .returning();
    if (!user) throw Error("Identity could not be established");
    await tx
      .insert(webSessions)
      .values({ userId: user.id, tokenHash: hashToken(token), expiresAt: expires });
  });
  (await cookies()).set(sessionCookie, token, {
    httpOnly: true,
    secure: new URL(settings().KURRIER_WEB_ORIGIN).protocol === "https:",
    sameSite: "lax",
    path: "/",
    expires,
  });
}
export async function destroySession() {
  const jar = await cookies();
  const token = jar.get(sessionCookie)?.value;
  if (token)
    await productDatabase()
      .delete(webSessions)
      .where(eq(webSessions.tokenHash, hashToken(token)));
  jar.delete(sessionCookie);
}
