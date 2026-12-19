import "server-only";
import { createAuthClient } from "@kurrier/auth-client";
import { settings } from "../config";

let client: ReturnType<typeof createAuthClient> | undefined;
export function authClient() {
  if (!client) {
    const config = settings();
    client = createAuthClient({
      issuer: config.KURRIER_AUTH_ISSUER,
      clientId: config.KURRIER_AUTH_CLIENT_ID,
      clientSecret: config.KURRIER_AUTH_CLIENT_SECRET,
      redirectUri: `${config.KURRIER_WEB_ORIGIN}/api/auth/callback`,
      allowLoopbackHttp: config.KURRIER_DEV_LOOPBACK === "true",
    });
  }
  return client;
}
