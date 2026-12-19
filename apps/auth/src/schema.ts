export * from "@kurrier/auth-core/schema";

// Historical tables remain represented so future additive migrations preserve them.
import {
  boolean,
  index,
  integer,
  pgSchema,
  primaryKey,
  text,
  timestamp,
  uniqueIndex,
  uuid,
} from "drizzle-orm/pg-core";
export const auth = pgSchema("auth");
export const identity = auth.table("service_identity", {
  name: text("name").primaryKey(),
});
export const users = auth.table("users", {
  id: uuid("id").primaryKey(),
  username: text("username").unique().notNull(),
  passwordHash: text("password_hash").notNull(),
  enabled: boolean("enabled").notNull().default(true),
});
export const clients = auth.table("clients", {
  id: text("id").primaryKey(),
  payload: text("payload").notNull(),
});
export const artifacts = auth.table(
  "artifacts",
  {
    model: text("model").notNull(),
    id: text("id").notNull(),
    payload: text("payload").notNull(),
    expiresAt: timestamp("expires_at", { withTimezone: true }),
    consumedAt: timestamp("consumed_at", { withTimezone: true }),
    grantId: text("grant_id"),
    uid: text("uid"),
    userCode: text("user_code"),
  },
  (t) => [
    primaryKey({ columns: [t.model, t.id] }),
    index("artifact_grant_idx").on(t.grantId),
    uniqueIndex("artifact_uid_idx").on(t.model, t.uid),
    uniqueIndex("artifact_user_code_idx").on(t.model, t.userCode),
  ],
);
export const revocations = auth.table(
  "revocations",
  {
    kind: text("kind").notNull(),
    id: text("id").notNull(),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
  },
  (t) => [primaryKey({ columns: [t.kind, t.id] })],
);
export const rateLimits = auth.table("rate_limits", {
  key: text("key").primaryKey(),
  window: integer("window_start").notNull(),
  count: integer("count").notNull(),
});
export const events = auth.table("security_events", {
  id: uuid("id").primaryKey(),
  event: text("event").notNull(),
  createdAt: timestamp("created_at", { withTimezone: true }).defaultNow().notNull(),
});
