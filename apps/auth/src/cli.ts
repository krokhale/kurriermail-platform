import { createHash, randomUUID } from "node:crypto";
import { lstat, readFile } from "node:fs/promises";
import { isAbsolute } from "node:path";
import { fileURLToPath } from "node:url";
import { baOauthClient } from "@kurrier/auth-core/schema";
import { symmetricEncrypt } from "better-auth/crypto";
import { generateExportedKeyPair } from "better-auth/plugins/jwt";
import { migrate } from "drizzle-orm/postgres-js/migrator";
import { z } from "zod";
import { loadConfig } from "./config.js";
import { openDatabase } from "./database.js";

async function main() {
  const [command, file] = process.argv.slice(2);
  const config = loadConfig();
  const database = openDatabase(config);
  const { sql } = database;
  try {
    await database.assertOperator();
    if (command === "migrate") {
      const runtime = process.env.AUTH_RUNTIME_ROLE;
      if (!runtime || !/^[a-z][a-z0-9_]{0,62}$/.test(runtime))
        throw new Error("Provide explicit AUTH_RUNTIME_ROLE");
      const [target] =
        await sql`SELECT r.rolsuper,r.rolbypassrls,r.rolcreatedb,r.rolcreaterole,r.rolinherit,r.rolname=current_user AS same,has_database_privilege(r.oid,current_database(),'CREATE') AS owner,EXISTS(SELECT 1 FROM pg_auth_members WHERE member=r.oid) AS member FROM pg_roles r WHERE r.rolname=${runtime}`;
      if (
        !target ||
        target.rolsuper ||
        target.rolbypassrls ||
        target.rolcreatedb ||
        target.rolcreaterole ||
        target.rolinherit ||
        target.same ||
        target.owner ||
        target.member
      )
        throw new Error("Runtime role must be separate and unprivileged before migration");
      await migrate(database.orm, {
        migrationsFolder: fileURLToPath(new URL("../migrations/", import.meta.url)),
        migrationsSchema: "auth_meta",
      });
      await sql`REVOKE ALL ON SCHEMA public FROM PUBLIC`;
      await sql`REVOKE ALL ON SCHEMA auth,auth_meta FROM PUBLIC`;
      await sql`REVOKE ALL ON ALL TABLES IN SCHEMA auth FROM ${sql(runtime)}`;
      await sql`GRANT USAGE ON SCHEMA auth TO ${sql(runtime)}`;
      await sql`GRANT SELECT ON auth.service_identity,auth.ba_oauth_client,auth.ba_jwks TO ${sql(runtime)}`;
      await sql`GRANT SELECT,INSERT,UPDATE,DELETE ON auth.ba_user,auth.ba_session,auth.ba_account,auth.ba_verification,auth.ba_rate_limit,auth.ba_oauth_access_token,auth.ba_oauth_refresh_token,auth.ba_oauth_consent,auth.ba_oauth_client_assertion,auth.rate_limits TO ${sql(runtime)}`;
      await sql`REVOKE UPDATE ON auth.ba_user FROM ${sql(runtime)}`;
      await sql`GRANT UPDATE(id,name,email,email_verified,image,created_at,updated_at) ON auth.ba_user TO ${sql(runtime)}`;
      await sql`GRANT SELECT ON auth.ba_oauth_resource,auth.ba_oauth_client_resource TO ${sql(runtime)}`;
      console.log(
        "Auth migrations and explicit Better Auth runtime grants applied; historical records retained.",
      );
    } else if (command === "keys-init" || command === "keys-rotate") {
      if (file)
        throw new Error("Better Auth keys are held in its Auth database, not a keyring file");
      await sql.begin(async (tx) => {
        await tx`SELECT pg_advisory_xact_lock(161,1)`;
        const [count] = await tx`SELECT count(*)::int AS count FROM auth.ba_jwks`;
        if (count?.count) await database.ready();
        if (command === "keys-init" && count?.count) return;
        if (command === "keys-rotate" && !count?.count)
          throw new Error("Initialize Auth keys first");
        if ((count?.count ?? 0) >= 5)
          throw new Error("Review key retention before rotating a bounded key set");
        const { publicWebKey, privateWebKey, alg } = await generateExportedKeyPair({
          jwks: { keyPairConfig: { alg: "RS256", modulusLength: 3072 } },
        });
        const privateKey = JSON.stringify(
          await symmetricEncrypt({
            key: config.secret,
            data: JSON.stringify(privateWebKey),
          }),
        );
        await tx`INSERT INTO auth.ba_jwks(id,public_key,private_key,created_at,alg) VALUES(${randomUUID()},${JSON.stringify(publicWebKey)},${privateKey},clock_timestamp(),${alg})`;
      });
      console.log(
        "Better Auth signing key operation completed; previous verification keys retained. No key material was printed.",
      );
    } else if (command === "register-client") {
      if (!file || !isAbsolute(file))
        throw new Error("Provide an absolute private client JSON file");
      const info = await lstat(file);
      if (!info.isFile() || info.mode & 0o077)
        throw new Error("Client input must be a private regular file");
      const parsed = z
        .object({
          client_id: z.string().regex(/^[a-zA-Z0-9_-]{3,80}$/),
          client_secret: z.string().min(43).max(256),
          client_name: z.string().min(1).max(100),
          email_ownership_proof: z.boolean().default(false),
          redirect_uris: z.array(z.url()).min(1).max(5),
          post_logout_redirect_uris: z.array(z.url()).min(1).max(5).optional(),
        })
        .strict()
        .safeParse(JSON.parse(await readFile(file, "utf8")));
      if (!parsed.success) throw new Error("Invalid private client registration");
      const input = parsed.data;
      for (const redirect of [...input.redirect_uris, ...(input.post_logout_redirect_uris ?? [])]) {
        const url = new URL(redirect);
        if (
          url.hash ||
          url.username ||
          url.password ||
          (url.protocol !== "https:" &&
            !(
              config.test &&
              url.protocol === "http:" &&
              ["127.0.0.1", "localhost", "[::1]"].includes(url.hostname)
            ))
        )
          throw new Error("Client requires exact HTTPS redirects, with loopback HTTP test-only");
      }
      await database.ready();
      await database.orm.insert(baOauthClient).values({
        id: randomUUID(),
        clientId: input.client_id,
        clientSecret: createHash("sha256").update(input.client_secret).digest("base64url"),
        name: input.client_name,
        metadata: { email_ownership_proof: input.email_ownership_proof },
        redirectUris: input.redirect_uris,
        scopes: ["openid", "profile", "email"],
        grantTypes: ["authorization_code"],
        responseTypes: ["code"],
        tokenEndpointAuthMethod: "client_secret_basic",
        applicationType: "web",
        subjectType: "public",
        requirePKCE: true,
        skipConsent: false,
        enableEndSession: Boolean(input.post_logout_redirect_uris?.length),
        postLogoutRedirectUris: input.post_logout_redirect_uris,
        disabled: false,
        createdAt: new Date(),
        updatedAt: new Date(),
      });
      console.log(
        "Explicit confidential client registered with hashed secret, exact redirects and S256 PKCE; no overwrite.",
      );
    } else throw new Error("Supported commands: migrate, keys-init, keys-rotate, register-client");
  } finally {
    await database.close();
  }
}
main().catch(() => {
  console.error(
    "Auth operator command failed; verify private input, dedicated role, database and configuration. No credentials were logged.",
  );
  process.exitCode = 1;
});
