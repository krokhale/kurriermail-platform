import "server-only";
import { createDatabase } from "@kurrier/db";
import { settings } from "./config";

const host = globalThis as typeof globalThis & {
  kurriermailProductDatabase?: ReturnType<typeof createDatabase>;
};
export function productDatabase() {
  host.kurriermailProductDatabase ??= createDatabase(settings().KURRIER_PRODUCT_DATABASE_URL);
  return host.kurriermailProductDatabase.db;
}
export async function closeProductDatabase() {
  const connection = host.kurriermailProductDatabase;
  delete host.kurriermailProductDatabase;
  await connection?.close();
}
