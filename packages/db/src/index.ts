import { drizzle } from "drizzle-orm/postgres-js";
import postgres from "postgres";

export function createDatabase(url: string) {
  const connection = postgres(url, { max: 5, prepare: false, connect_timeout: 5 });
  return { db: drizzle(connection), close: () => connection.end() };
}
export type Database = ReturnType<typeof createDatabase>["db"];
