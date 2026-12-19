import "server-only";
import { EncryptJWT, jwtDecrypt } from "jose";
import { settings } from "../config";
export const flowCookie = "kurriermail.auth-flow";
const key = () => Buffer.from(settings().KURRIER_WEB_SESSION_SECRET, "hex");
export async function sealFlow(flow: Record<string, unknown>) {
  return new EncryptJWT(flow)
    .setProtectedHeader({ alg: "dir", enc: "A256GCM" })
    .setIssuer("kurriermail-web")
    .setAudience("auth-flow")
    .setIssuedAt()
    .setExpirationTime("10m")
    .encrypt(key());
}
export async function openFlow(value: string) {
  const { payload } = await jwtDecrypt(value, key(), {
    issuer: "kurriermail-web",
    audience: "auth-flow",
    keyManagementAlgorithms: ["dir"],
    contentEncryptionAlgorithms: ["A256GCM"],
  });
  const { state, nonce, verifier, locale } = payload;
  return { state, nonce, verifier, locale };
}
export const logoutCookie = "kurriermail.logout-flow";
export async function sealLogout(state: string) {
  return new EncryptJWT({ state })
    .setProtectedHeader({ alg: "dir", enc: "A256GCM" })
    .setIssuer("kurriermail-web")
    .setAudience("logout-flow")
    .setIssuedAt()
    .setExpirationTime("10m")
    .encrypt(key());
}
export async function verifyLogout(value: string, state: string | null) {
  const result = await jwtDecrypt(value, key(), {
    issuer: "kurriermail-web",
    audience: "logout-flow",
    keyManagementAlgorithms: ["dir"],
    contentEncryptionAlgorithms: ["A256GCM"],
  });
  return (
    typeof state === "string" &&
    typeof result.payload.state === "string" &&
    state === result.payload.state
  );
}
