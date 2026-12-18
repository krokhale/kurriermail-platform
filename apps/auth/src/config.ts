import { isIP } from "node:net";
import { isAbsolute } from "node:path";
import { ZAuthSmtpConfig } from "@kurrier/auth-core/smtp";
import { z } from "zod";

const options = z.object({
  AUTH_DATABASE_URL: z.url(),
  AUTH_DATABASE_NAME: z.string().regex(/^[a-z][a-z0-9_]{0,62}$/),
  AUTH_ISSUER: z.url(),
  AUTH_HOST: z.string().default("127.0.0.1"),
  AUTH_PORT: z.coerce.number().int().min(1).max(65535).default(4100),
  AUTH_SECRET: z.string().regex(/^[a-f0-9]{64}$/i),
  AUTH_TRUSTED_PROXIES: z.string().default("[]"),
  AUTH_TEST_MODE: z.enum(["true", "false"]).default("false"),
  NODE_ENV: z.enum(["test", "development", "production"]).default("production"),
  AUTH_TEST_NOTIFICATIONS_PATH: z.string().optional(),
  AUTH_GOOGLE_CLIENT_ID: z.string().min(1).optional(),
  AUTH_GOOGLE_CLIENT_SECRET: z.string().min(1).optional(),
  AUTH_UPSTREAM_ISSUER: z.url().optional(),
  AUTH_UPSTREAM_CLIENT_ID: z.string().min(1).optional(),
  AUTH_UPSTREAM_CLIENT_SECRET: z.string().min(1).optional(),
});
export type Config = ReturnType<typeof loadConfig>;
export function loadConfig(env: NodeJS.ProcessEnv = process.env) {
  const parsed = options.safeParse(env);
  if (!parsed.success)
    throw new Error(
      `Invalid Auth settings: ${parsed.error.issues.map((i) => i.path.join(".")).join(", ")}`,
    );
  const value = parsed.data;
  for (const key of [
    "AUTH_STORAGE_KEY",
    "AUTH_COOKIE_KEYS",
    "AUTH_JWKS_PATH",
    "AUTH_CODE_TTL",
    "AUTH_TOKEN_TTL",
    "AUTH_INTERACTION_TTL",
    "AUTH_SESSION_IDLE_TTL",
    "AUTH_SESSION_ABSOLUTE_TTL",
  ]) {
    if (env[key])
      throw new Error("Legacy Auth configuration must be reviewed before using Better Auth");
  }
  if (env.BETTER_AUTH_TRUSTED_ORIGINS)
    throw new Error("Auth trusted origins must come from its fixed configuration");
  const issuer = new URL(value.AUTH_ISSUER),
    database = new URL(value.AUTH_DATABASE_URL);
  const test = value.AUTH_TEST_MODE === "true";
  if (
    !["postgres:", "postgresql:"].includes(database.protocol) ||
    decodeURIComponent(database.pathname.slice(1)) !== value.AUTH_DATABASE_NAME
  )
    throw new Error("Auth requires its explicit logical database");
  if (issuer.username || issuer.password || issuer.search || issuer.hash || issuer.pathname !== "/")
    throw new Error("Auth issuer must be a fixed origin");
  if (
    test &&
    (value.NODE_ENV !== "test" ||
      issuer.hostname !== "127.0.0.1" ||
      issuer.protocol !== "http:" ||
      value.AUTH_HOST !== "127.0.0.1")
  )
    throw new Error("Synthetic Auth requires test mode and loopback HTTP");
  if (!test && issuer.protocol !== "https:")
    throw new Error("Auth requires HTTPS outside isolated tests");
  let proxies: unknown;
  try {
    proxies = JSON.parse(value.AUTH_TRUSTED_PROXIES);
  } catch {
    throw new Error("Invalid trusted proxy list");
  }
  const proxy = z
    .array(
      z.string().refine((x) => {
        const [address, prefix, ...rest] = x.split("/");
        const version = isIP(address ?? "");
        return (
          !rest.length &&
          version !== 0 &&
          (prefix === undefined ||
            (/^\d{1,3}$/.test(prefix) && +prefix <= (version === 4 ? 32 : 128)))
        );
      }),
    )
    .max(20)
    .safeParse(proxies);
  if (!proxy.success) throw new Error("Trusted proxies must be explicit IP addresses or networks");
  if (
    value.AUTH_TEST_NOTIFICATIONS_PATH &&
    (!test || !isAbsolute(value.AUTH_TEST_NOTIFICATIONS_PATH))
  )
    throw new Error("Notification capture requires an absolute private path in isolated test mode");
  const googleValues = [value.AUTH_GOOGLE_CLIENT_ID, value.AUTH_GOOGLE_CLIENT_SECRET];
  const upstreamValues = [
    value.AUTH_UPSTREAM_ISSUER,
    value.AUTH_UPSTREAM_CLIENT_ID,
    value.AUTH_UPSTREAM_CLIENT_SECRET,
  ];
  if (
    (googleValues.some(Boolean) && !googleValues.every(Boolean)) ||
    (upstreamValues.some(Boolean) && !upstreamValues.every(Boolean))
  )
    throw new Error("Provider configuration must be complete");
  const google =
    value.AUTH_GOOGLE_CLIENT_ID && value.AUTH_GOOGLE_CLIENT_SECRET
      ? {
          clientId: value.AUTH_GOOGLE_CLIENT_ID,
          clientSecret: value.AUTH_GOOGLE_CLIENT_SECRET,
        }
      : undefined;
  const upstream =
    value.AUTH_UPSTREAM_ISSUER && value.AUTH_UPSTREAM_CLIENT_ID && value.AUTH_UPSTREAM_CLIENT_SECRET
      ? {
          issuer: value.AUTH_UPSTREAM_ISSUER,
          clientId: value.AUTH_UPSTREAM_CLIENT_ID,
          clientSecret: value.AUTH_UPSTREAM_CLIENT_SECRET,
        }
      : undefined;
  if (upstream) {
    const url = new URL(upstream.issuer);
    if (url.protocol !== "https:" || url.username || url.password || url.search || url.hash)
      throw new Error("Upstream issuer requires HTTPS");
  }
  const smtpValues = Object.keys(ZAuthSmtpConfig.shape).some((key) => env[key] !== undefined);
  const smtp = smtpValues ? ZAuthSmtpConfig.safeParse(env) : undefined;
  if (smtp && !smtp.success)
    throw new Error(
      "Invalid Auth SMTP settings: " +
        smtp.error.issues.map((issue) => issue.path.join(".")).join(", "),
    );
  if (test && smtpValues)
    throw new Error("Isolated Auth uses private notification capture, not SMTP");
  return {
    smtp: smtp?.success ? smtp.data : undefined,
    databaseUrl: value.AUTH_DATABASE_URL,
    databaseName: value.AUTH_DATABASE_NAME,
    issuer: issuer.origin,
    host: value.AUTH_HOST,
    port: value.AUTH_PORT,
    secret: value.AUTH_SECRET,
    trustedProxies: proxy.data,
    test,
    notificationsPath: value.AUTH_TEST_NOTIFICATIONS_PATH,
    google,
    upstream,
  };
}
