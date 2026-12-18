import "server-only";
import { lstat, readFile } from "node:fs/promises";
import { createEngineClient, type EngineClient } from "@kurrier/engine";
import { importJWK } from "jose";
import { settings } from "../config";

let client: Promise<EngineClient> | undefined;
async function key(path: string | undefined) {
  if (!path) throw Error("Engine signing configuration is incomplete");
  const stat = await lstat(path);
  if (!stat.isFile() || stat.isSymbolicLink() || stat.size > 8192 || stat.mode & 0o077)
    throw Error("Engine key file is unavailable");
  const key = await importJWK(JSON.parse(await readFile(path, "utf8")), "EdDSA");
  if (key instanceof Uint8Array) throw Error("Invalid engine key type");
  return key;
}
export function engineClient(): Promise<EngineClient> {
  client ??= (async () => {
    const config = settings();
    const baseUrl = process.env.KURRIER_ENGINE_URL;
    if (!baseUrl) throw Error("Engine URL is not configured");
    return createEngineClient({
      baseUrl,
      issuer: "urn:kurriermail:web",
      allowLoopbackHttp: config.KURRIER_DEV_LOOPBACK === "true",
      management: {
        kid: process.env.KURRIER_ENGINE_MANAGEMENT_KID ?? "management-dev",
        key: await key(process.env.KURRIER_ENGINE_MANAGEMENT_KEY_FILE),
      },
      delegation: {
        kid: process.env.KURRIER_ENGINE_DELEGATION_KID ?? "delegation-dev",
        key: await key(process.env.KURRIER_ENGINE_DELEGATION_KEY_FILE),
      },
    });
  })().catch(() => {
    client = undefined;
    throw Error("Mail engine is unavailable");
  });
  return client;
}
