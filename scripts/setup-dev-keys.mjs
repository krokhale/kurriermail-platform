import { createPrivateKey, generateKeyPairSync } from "node:crypto";
import { lstat, mkdir, readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";

const directory = resolve("local");
await mkdir(directory, { recursive: true, mode: 0o700 });
const keys = [];
for (const kind of ["management", "delegation"]) {
  const path = resolve(directory, `${kind}-private.jwk`);
  let jwk;
  try {
    const stat = await lstat(path);
    if (!stat.isFile() || stat.isSymbolicLink() || stat.mode & 0o077)
      throw Error("Unsafe development key file");
    jwk = JSON.parse(await readFile(path, "utf8"));
  } catch (error) {
    if (error.code !== "ENOENT") throw error;
    const { privateKey } = generateKeyPairSync("ed25519");
    jwk = privateKey.export({ format: "jwk" });
    await writeFile(path, JSON.stringify(jwk), { mode: 0o600, flag: "wx" });
  }
  createPrivateKey({ key: jwk, format: "jwk" });
  keys.push({
    kid: `${kind}-dev`,
    kind,
    x: jwk.x,
    scopes: kind === "management" ? ["provision", "credentials", "operations:read"] : [],
  });
}
await writeFile(
  resolve(directory, "engine-auth.json"),
  JSON.stringify(
    {
      issuer: "urn:kurriermail:web",
      application: "kurriermail",
      authIssuers: ["http://127.0.0.1:4120/api/auth"],
      keys,
    },
    null,
    2,
  ),
  { mode: 0o600 },
);
console.log(
  "Development keys ready; public engine configuration: local/engine-auth.json. No private values printed.",
);
