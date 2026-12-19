import { readFile } from "node:fs/promises";
import postgres from "postgres";

const config = JSON.parse(
  await readFile(new URL("../local/development.json", import.meta.url), "utf8"),
);
if (
  !Object.values(config).every((value) => typeof value === "string" && /^[a-f0-9]{64}$/.test(value))
)
  throw Error("Invalid private development configuration");
const sql = postgres({
  host: "127.0.0.1",
  port: 25437,
  user: "postgres",
  password: config.postgres,
  database: "postgres",
  max: 1,
  onnotice() {},
});
try {
  for (const [name, password] of [
    ["kurriermail_product", config.product],
    ["kurriermail_auth_owner", config.authOwner],
    ["kurriermail_auth_runtime", config.authRuntime],
  ]) {
    const [exists] = await sql`SELECT 1 FROM pg_roles WHERE rolname=${name}`;
    if (!exists)
      await sql.unsafe(
        `CREATE ROLE ${name} LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS PASSWORD '${password}'`,
      );
  }
  for (const [name, owner] of [
    ["kurriermail_product_dev", "kurriermail_product"],
    ["kurriermail_product_test", "kurriermail_product"],
    ["kurriermail_auth_dev", "kurriermail_auth_owner"],
  ]) {
    const [exists] = await sql`SELECT 1 FROM pg_database WHERE datname=${name}`;
    if (!exists) await sql.unsafe(`CREATE DATABASE ${name} OWNER ${owner}`);
    await sql.unsafe(`REVOKE CONNECT ON DATABASE ${name} FROM PUBLIC`);
    await sql.unsafe(`GRANT CONNECT ON DATABASE ${name} TO ${owner}`);
  }
  await sql.unsafe("GRANT CONNECT ON DATABASE kurriermail_auth_dev TO kurriermail_auth_runtime");
  await sql.unsafe("REVOKE CONNECT ON DATABASE postgres, template1 FROM PUBLIC");
  console.log("Dedicated development databases/roles ready; existing records preserved.");
} catch (error) {
  const code =
    typeof error.code === "string" && /^[A-Z0-9_]+$/.test(error.code) ? error.code : "unavailable";
  console.error(`Development database setup failed (${code}); private diagnostics omitted.`);
  process.exitCode = 1;
} finally {
  await sql.end();
}
