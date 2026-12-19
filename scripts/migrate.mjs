import { readdir, readFile } from "node:fs/promises";
import postgres from "postgres";

const url = process.env.KURRIER_PRODUCT_DATABASE_URL;
if (!url) throw Error("Product database is not configured");
const sql = postgres(url, { max: 1, onnotice() {} });
try {
  await sql`CREATE TABLE IF NOT EXISTS product_migrations (name text PRIMARY KEY, applied_at timestamptz NOT NULL DEFAULT now())`;
  for (const file of (await readdir(new URL("../apps/web/db/migrations/", import.meta.url)))
    .filter((name) => /^\d+_[a-z0-9_]+\.sql$/.test(name))
    .sort()) {
    await sql.begin(async (tx) => {
      await tx`SELECT pg_advisory_xact_lock(742191)`;
      const [applied] = await tx`SELECT name FROM product_migrations WHERE name=${file}`;
      if (applied) return;
      await tx.unsafe(
        await readFile(new URL(`../apps/web/db/migrations/${file}`, import.meta.url), "utf8"),
      );
      await tx`INSERT INTO product_migrations(name) VALUES(${file})`;
    });
    console.log(`Migration available: ${file}`);
  }
} catch (error) {
  const code =
    typeof error.code === "string" && /^[A-Z0-9_]+$/.test(error.code) ? error.code : "unavailable";
  console.error(`Product migration failed (${code}); private diagnostics omitted.`);
  process.exitCode = 1;
} finally {
  await sql.end();
}
