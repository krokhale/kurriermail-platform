import * as schema from "@kurrier/auth-core/schema";
import { symmetricDecrypt } from "better-auth/crypto";
import { drizzle } from "drizzle-orm/postgres-js";
import { importJWK } from "jose";
import postgres from "postgres";
import type { Config } from "./config.js";

export function openDatabase(config: Config) {
  const sql = postgres(config.databaseUrl, {
    max: 10,
    connect_timeout: 3,
    idle_timeout: 10,
    connection: { application_name: "kurrier-auth", statement_timeout: 5000 },
    onnotice: () => {},
  });
  const orm = drizzle(sql, { schema });
  return {
    sql,
    orm,
    async assertOperator() {
      const [role] =
        await sql`SELECT rolsuper,rolbypassrls,rolcreatedb,rolcreaterole,rolinherit FROM pg_roles WHERE rolname=current_user`;
      const [access] =
        await sql`SELECT pg_get_userbyid(datdba)=current_user AS owner, EXISTS(SELECT 1 FROM pg_auth_members WHERE member=(SELECT oid FROM pg_roles WHERE rolname=current_user)) AS member FROM pg_database WHERE datname=current_database()`;
      if (
        !role ||
        role.rolsuper ||
        role.rolbypassrls ||
        role.rolcreatedb ||
        role.rolcreaterole ||
        role.rolinherit ||
        !access?.owner ||
        access.member
      )
        throw new Error("Use the dedicated unprivileged Auth database owner for operator commands");
      const foreign =
        await sql`SELECT n.nspname FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace WHERE c.relkind IN ('r','p') AND n.nspname NOT IN ('auth','auth_meta','pg_catalog','information_schema') AND n.nspname NOT LIKE 'pg_%' LIMIT 1`;
      if (foreign.length) throw new Error("Refusing a database with unrelated application tables");
    },
    async assertRuntime() {
      const [role] =
        await sql`SELECT rolsuper,rolbypassrls,rolcreatedb,rolcreaterole,rolinherit FROM pg_roles WHERE rolname=current_user`;
      const [access] =
        await sql`SELECT has_database_privilege(current_database(),'CREATE') AS create_db,has_schema_privilege('auth','CREATE') AS create_schema,EXISTS(SELECT 1 FROM pg_auth_members WHERE member=(SELECT oid FROM pg_roles WHERE rolname=current_user)) AS member`;
      if (
        !role ||
        role.rolsuper ||
        role.rolbypassrls ||
        role.rolcreatedb ||
        role.rolcreaterole ||
        role.rolinherit ||
        !access ||
        access.create_db ||
        access.create_schema ||
        access.member
      )
        throw new Error("Auth runtime requires a separate restricted role");
      const [writes] =
        await sql`SELECT has_table_privilege('auth.ba_oauth_client','INSERT') OR has_table_privilege('auth.ba_oauth_client','UPDATE') OR has_table_privilege('auth.ba_oauth_client','DELETE') OR has_table_privilege('auth.ba_jwks','INSERT') OR has_table_privilege('auth.ba_jwks','UPDATE') OR has_table_privilege('auth.ba_jwks','DELETE') OR has_column_privilege('auth.ba_user','enabled','UPDATE') OR has_column_privilege('auth.ba_user','legacy_password_login','UPDATE') OR has_table_privilege('auth.users','UPDATE') OR has_table_privilege('auth.clients','INSERT') AS forbidden`;
      if (writes?.forbidden)
        throw new Error("Auth runtime has operator or legacy writer privileges");
      await this.ready();
    },
    async ready() {
      const [row] = await sql`SELECT name FROM auth.service_identity WHERE name='kurrier-auth'`;
      if (!row) throw new Error("Not an initialized Auth database");
      const [key] =
        await sql`SELECT id,private_key FROM auth.ba_jwks ORDER BY created_at DESC LIMIT 1`;
      if (!key) throw new Error("Auth signing keys require explicit operator initialization");
      const privateKey = JSON.parse(
        await symmetricDecrypt({
          key: config.secret,
          data: JSON.parse(key.private_key),
        }),
      );
      await importJWK(privateKey, "RS256");
      await sql`SELECT id FROM auth.ba_user LIMIT 0`;
    },
    async close() {
      await sql.end({ timeout: 5 });
    },
  };
}
export type Database = ReturnType<typeof openDatabase>;
