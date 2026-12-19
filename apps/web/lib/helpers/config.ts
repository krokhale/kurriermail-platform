import "server-only";
import { z } from "zod";

const configSchema = z.object({
  KURRIER_WEB_ORIGIN: z.url(),
  KURRIER_AUTH_ISSUER: z.url(),
  KURRIER_AUTH_CLIENT_ID: z.string().min(1),
  KURRIER_AUTH_CLIENT_SECRET: z.string().min(32),
  KURRIER_WEB_SESSION_SECRET: z.string().regex(/^[a-f0-9]{64}$/i),
  KURRIER_PRODUCT_DATABASE_URL: z.string().min(1),
  KURRIER_DEV_LOOPBACK: z.enum(["true", "false"]).default("false"),
});
export function settings() {
  const parsed = configSchema.safeParse(process.env);
  if (!parsed.success) throw Error("Kurriermail runtime configuration is incomplete");
  const value = parsed.data;
  for (const input of [value.KURRIER_WEB_ORIGIN, value.KURRIER_AUTH_ISSUER]) {
    const url = new URL(input);
    if (
      url.username ||
      url.password ||
      url.search ||
      url.hash ||
      (url.protocol !== "https:" &&
        !(
          value.KURRIER_DEV_LOOPBACK === "true" &&
          url.protocol === "http:" &&
          ["127.0.0.1", "localhost"].includes(url.hostname)
        ))
    )
      throw Error("Kurriermail requires fixed secure origins");
  }
  if (new URL(value.KURRIER_WEB_ORIGIN).pathname !== "/") throw Error("Invalid Web origin");
  return value;
}
