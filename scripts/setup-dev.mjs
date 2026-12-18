import { randomBytes } from "node:crypto";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";

const root = resolve("local");
await mkdir(root, { recursive: true, mode: 0o700 });
const path = resolve(root, "development.json");
let config;
try {
  config = JSON.parse(await readFile(path, "utf8"));
} catch (error) {
  if (error.code !== "ENOENT") throw error;
  const secret = () => randomBytes(32).toString("hex");
  config = {
    postgres: secret(),
    product: secret(),
    authOwner: secret(),
    authRuntime: secret(),
    authSecret: secret(),
    webSecret: secret(),
    clientSecret: secret(),
  };
  await writeFile(path, JSON.stringify(config), { mode: 0o600, flag: "wx" });
}
const productUrl = `postgresql://kurriermail_product:${config.product}@127.0.0.1:25437/kurriermail_product_dev`;
const authUrl = (role, password) =>
  `postgresql://${role}:${password}@127.0.0.1:25437/kurriermail_auth_dev`;
const publicAuth = "http://127.0.0.1:4120";
const settings = {
  KURRIER_WEB_ORIGIN: "http://127.0.0.1:3020",
  KURRIER_AUTH_ISSUER: `${publicAuth}/api/auth`,
  KURRIER_AUTH_CLIENT_ID: "kurriermail-web-dev",
  KURRIER_AUTH_CLIENT_SECRET: config.clientSecret,
  KURRIER_WEB_SESSION_SECRET: config.webSecret,
  KURRIER_PRODUCT_DATABASE_URL: productUrl,
  KURRIER_DEV_LOOPBACK: "true",
  KURRIER_ENGINE_URL: "http://127.0.0.1:21994",
  KURRIER_ENGINE_MANAGEMENT_KEY_FILE: resolve(root, "management-private.jwk"),
  KURRIER_ENGINE_DELEGATION_KEY_FILE: resolve(root, "delegation-private.jwk"),
  KURRIER_ENGINE_MANAGEMENT_KID: "management-dev",
  KURRIER_ENGINE_DELEGATION_KID: "delegation-dev",
};
const env = (values) =>
  `${Object.entries(values)
    .map(([key, value]) => `${key}=${JSON.stringify(value)}`)
    .join("\n")}\n`;
await writeFile(resolve(root, "web.env"), env(settings), { mode: 0o600 });
await writeFile(
  resolve(root, "test.env"),
  env({
    ...settings,
    KURRIER_PRODUCT_DATABASE_URL: productUrl.replace(
      "kurriermail_product_dev",
      "kurriermail_product_test",
    ),
  }),
  { mode: 0o600 },
);
const auth = {
  NODE_ENV: "test",
  AUTH_TEST_MODE: "true",
  AUTH_DATABASE_NAME: "kurriermail_auth_dev",
  AUTH_ISSUER: publicAuth,
  AUTH_HOST: "127.0.0.1",
  AUTH_PORT: "4120",
  AUTH_SECRET: config.authSecret,
  AUTH_TEST_NOTIFICATIONS_PATH: resolve(root, "auth-notifications.jsonl"),
};
await writeFile(
  resolve(root, "auth.env"),
  env({ ...auth, AUTH_DATABASE_URL: authUrl("kurriermail_auth_runtime", config.authRuntime) }),
  { mode: 0o600 },
);
await writeFile(
  resolve(root, "auth-operator.env"),
  env({
    ...auth,
    AUTH_DATABASE_URL: authUrl("kurriermail_auth_owner", config.authOwner),
    AUTH_RUNTIME_ROLE: "kurriermail_auth_runtime",
  }),
  { mode: 0o600 },
);
await writeFile(
  resolve(root, "client.json"),
  JSON.stringify({
    client_id: "kurriermail-web-dev",
    client_secret: config.clientSecret,
    client_name: "Kurriermail development",
    redirect_uris: ["http://127.0.0.1:3020/api/auth/callback"],
    post_logout_redirect_uris: ["http://127.0.0.1:3020/api/auth/signed-out"],
  }),
  { mode: 0o600 },
);
await writeFile(
  resolve(root, "compose.env"),
  env({ KURRIER_DEV_POSTGRES_PASSWORD: config.postgres }),
  { mode: 0o600 },
);
await writeFile(
  resolve(root, "compose.yaml"),
  `name: kurriermail-product-dev
services:
  postgres:
    image: postgres:18.6
    environment:
      POSTGRES_PASSWORD: \${KURRIER_DEV_POSTGRES_PASSWORD}
    ports:
      - "127.0.0.1:25437:5432"
    volumes:
      - product-pg:/var/lib/postgresql
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U postgres"]
      interval: 1s
      timeout: 3s
      retries: 30
volumes:
  product-pg:
`,
);
console.log(
  "Private isolated development configuration ready in local/. No secret values printed.",
);
