import { relations, sql } from "drizzle-orm";
import {
  bigint,
  boolean,
  index,
  integer,
  jsonb,
  pgSchema,
  text,
  timestamp,
  uniqueIndex,
  uuid,
} from "drizzle-orm/pg-core";

export const authSchema = pgSchema("auth");

export const baUser = authSchema.table("ba_user", {
  id: uuid("id").default(sql`pg_catalog.gen_random_uuid()`).primaryKey(),
  name: text("name").notNull(),
  email: text("email").notNull().unique(),
  emailVerified: boolean("email_verified").default(false).notNull(),
  image: text("image"),
  createdAt: timestamp("created_at", { withTimezone: true }).defaultNow().notNull(),
  updatedAt: timestamp("updated_at", { withTimezone: true })
    .defaultNow()
    .$onUpdate(() => /* @__PURE__ */ new Date())
    .notNull(),
  enabled: boolean("enabled").default(true).notNull(),
  legacyPasswordLogin: boolean("legacy_password_login").default(false).notNull(),
});

export const baSession = authSchema.table(
  "ba_session",
  {
    id: uuid("id").default(sql`pg_catalog.gen_random_uuid()`).primaryKey(),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
    token: text("token").notNull().unique(),
    createdAt: timestamp("created_at", { withTimezone: true }).defaultNow().notNull(),
    updatedAt: timestamp("updated_at", { withTimezone: true })
      .$onUpdate(() => /* @__PURE__ */ new Date())
      .notNull(),
    ipAddress: text("ip_address"),
    userAgent: text("user_agent"),
    userId: uuid("user_id")
      .notNull()
      .references(() => baUser.id, { onDelete: "cascade" }),
  },
  (table) => [index("baSession_userId_idx").on(table.userId)],
);

export const baAccount = authSchema.table(
  "ba_account",
  {
    id: uuid("id").default(sql`pg_catalog.gen_random_uuid()`).primaryKey(),
    accountId: text("account_id").notNull(),
    providerId: text("provider_id").notNull(),
    userId: uuid("user_id")
      .notNull()
      .references(() => baUser.id, { onDelete: "cascade" }),
    accessToken: text("access_token"),
    refreshToken: text("refresh_token"),
    idToken: text("id_token"),
    accessTokenExpiresAt: timestamp("access_token_expires_at", {
      withTimezone: true,
    }),
    refreshTokenExpiresAt: timestamp("refresh_token_expires_at", {
      withTimezone: true,
    }),
    scope: text("scope"),
    password: text("password"),
    createdAt: timestamp("created_at", { withTimezone: true }).defaultNow().notNull(),
    updatedAt: timestamp("updated_at", { withTimezone: true })
      .$onUpdate(() => /* @__PURE__ */ new Date())
      .notNull(),
  },
  (table) => [
    index("baAccount_userId_idx").on(table.userId),
    uniqueIndex("ba_account_identity_unique").on(table.providerId, table.accountId),
  ],
);

export const baVerification = authSchema.table(
  "ba_verification",
  {
    id: uuid("id").default(sql`pg_catalog.gen_random_uuid()`).primaryKey(),
    identifier: text("identifier").notNull(),
    value: text("value").notNull(),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
    createdAt: timestamp("created_at", { withTimezone: true }).defaultNow().notNull(),
    updatedAt: timestamp("updated_at", { withTimezone: true })
      .defaultNow()
      .$onUpdate(() => /* @__PURE__ */ new Date())
      .notNull(),
  },
  (table) => [index("baVerification_identifier_idx").on(table.identifier)],
);

export const baJwks = authSchema.table("ba_jwks", {
  id: uuid("id").default(sql`pg_catalog.gen_random_uuid()`).primaryKey(),
  publicKey: text("public_key").notNull(),
  privateKey: text("private_key").notNull(),
  createdAt: timestamp("created_at", { withTimezone: true }).notNull(),
  expiresAt: timestamp("expires_at", { withTimezone: true }),
  alg: text("alg"),
  crv: text("crv"),
});

export const baOauthClient = authSchema.table(
  "ba_oauth_client",
  {
    id: uuid("id").default(sql`pg_catalog.gen_random_uuid()`).primaryKey(),
    clientId: text("client_id").notNull().unique(),
    clientSecret: text("client_secret"),
    clientDiscoveryId: text("client_discovery_id"),
    disabled: boolean("disabled").default(false),
    skipConsent: boolean("skip_consent"),
    enableEndSession: boolean("enable_end_session"),
    subjectType: text("subject_type"),
    scopes: text("scopes").array(),
    clientCredentialsScopes: text("client_credentials_scopes").array().default([]),
    userId: uuid("user_id").references(() => baUser.id, {
      onDelete: "cascade",
    }),
    createdAt: timestamp("created_at", { withTimezone: true }),
    updatedAt: timestamp("updated_at", { withTimezone: true }),
    name: text("name"),
    uri: text("uri"),
    icon: text("icon"),
    contacts: text("contacts").array(),
    tos: text("tos"),
    policy: text("policy"),
    softwareId: text("software_id"),
    softwareVersion: text("software_version"),
    softwareStatement: text("software_statement"),
    redirectUris: text("redirect_uris").array().notNull(),
    postLogoutRedirectUris: text("post_logout_redirect_uris").array(),
    backchannelLogoutUri: text("backchannel_logout_uri"),
    backchannelLogoutSessionRequired: boolean("backchannel_logout_session_required"),
    tokenEndpointAuthMethod: text("token_endpoint_auth_method"),
    applicationType: text("application_type"),
    jwks: text("jwks"),
    jwksUri: text("jwks_uri"),
    grantTypes: text("grant_types").array(),
    responseTypes: text("response_types").array(),
    requirePKCE: boolean("require_pkce"),
    dpopBoundAccessTokens: boolean("dpop_bound_access_tokens").default(false),
    referenceId: text("reference_id"),
    metadata: jsonb("metadata"),
  },
  (table) => [index("baOauthClient_userId_idx").on(table.userId)],
);

export const baOauthResource = authSchema.table("ba_oauth_resource", {
  id: uuid("id").default(sql`pg_catalog.gen_random_uuid()`).primaryKey(),
  identifier: text("identifier").notNull().unique(),
  name: text("name").notNull(),
  accessTokenTtl: integer("access_token_ttl"),
  refreshTokenTtl: integer("refresh_token_ttl"),
  signingAlgorithm: text("signing_algorithm"),
  signingKeyId: text("signing_key_id"),
  allowedScopes: text("allowed_scopes").array(),
  customClaims: jsonb("custom_claims"),
  dpopBoundAccessTokensRequired: boolean("dpop_bound_access_tokens_required").default(false),
  disabled: boolean("disabled").default(false),
  createdAt: timestamp("created_at", { withTimezone: true }),
  updatedAt: timestamp("updated_at", { withTimezone: true }),
  policyVersion: integer("policy_version").default(1),
  metadata: jsonb("metadata"),
});

export const baOauthClientResource = authSchema.table(
  "ba_oauth_client_resource",
  {
    id: uuid("id").default(sql`pg_catalog.gen_random_uuid()`).primaryKey(),
    clientId: text("client_id")
      .notNull()
      .references(() => baOauthClient.clientId, { onDelete: "cascade" }),
    resourceId: text("resource_id")
      .notNull()
      .references(() => baOauthResource.identifier, { onDelete: "cascade" }),
    metadata: jsonb("metadata"),
    createdAt: timestamp("created_at", { withTimezone: true }),
  },
  (table) => [
    uniqueIndex("baOauthClientResource_clientId_resourceId_uidx").on(
      table.clientId,
      table.resourceId,
    ),
    index("baOauthClientResource_clientId_idx").on(table.clientId),
    index("baOauthClientResource_resourceId_idx").on(table.resourceId),
  ],
);

export const baOauthRefreshToken = authSchema.table(
  "ba_oauth_refresh_token",
  {
    id: uuid("id").default(sql`pg_catalog.gen_random_uuid()`).primaryKey(),
    token: text("token").notNull().unique(),
    clientId: text("client_id")
      .notNull()
      .references(() => baOauthClient.clientId, { onDelete: "cascade" }),
    sessionId: uuid("session_id").references(() => baSession.id, {
      onDelete: "set null",
    }),
    userId: uuid("user_id")
      .notNull()
      .references(() => baUser.id, { onDelete: "cascade" }),
    referenceId: text("reference_id"),
    authorizationCodeId: text("authorization_code_id"),
    resources: text("resources").array(),
    requestedUserInfoClaims: text("requested_user_info_claims").array(),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull(),
    revoked: timestamp("revoked", { withTimezone: true }),
    rotatedAt: timestamp("rotated_at", { withTimezone: true }),
    rotationReplayResponse: text("rotation_replay_response"),
    rotationReplayExpiresAt: timestamp("rotation_replay_expires_at", {
      withTimezone: true,
    }),
    authTime: timestamp("auth_time", { withTimezone: true }),
    confirmation: jsonb("confirmation"),
    scopes: text("scopes").array().notNull(),
  },
  (table) => [
    index("baOauthRefreshToken_clientId_idx").on(table.clientId),
    index("baOauthRefreshToken_sessionId_idx").on(table.sessionId),
    index("baOauthRefreshToken_userId_idx").on(table.userId),
    index("baOauthRefreshToken_authorizationCodeId_idx").on(table.authorizationCodeId),
  ],
);

export const baOauthAccessToken = authSchema.table(
  "ba_oauth_access_token",
  {
    id: uuid("id").default(sql`pg_catalog.gen_random_uuid()`).primaryKey(),
    token: text("token").notNull().unique(),
    clientId: text("client_id")
      .notNull()
      .references(() => baOauthClient.clientId, { onDelete: "cascade" }),
    sessionId: uuid("session_id").references(() => baSession.id, {
      onDelete: "set null",
    }),
    userId: uuid("user_id").references(() => baUser.id, {
      onDelete: "cascade",
    }),
    referenceId: text("reference_id"),
    authorizationCodeId: text("authorization_code_id"),
    resources: text("resources").array(),
    requestedUserInfoClaims: text("requested_user_info_claims").array(),
    refreshId: uuid("refresh_id").references(() => baOauthRefreshToken.id, {
      onDelete: "cascade",
    }),
    expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull(),
    revoked: timestamp("revoked", { withTimezone: true }),
    confirmation: jsonb("confirmation"),
    scopes: text("scopes").array().notNull(),
  },
  (table) => [
    index("baOauthAccessToken_clientId_idx").on(table.clientId),
    index("baOauthAccessToken_sessionId_idx").on(table.sessionId),
    index("baOauthAccessToken_userId_idx").on(table.userId),
    index("baOauthAccessToken_authorizationCodeId_idx").on(table.authorizationCodeId),
    index("baOauthAccessToken_refreshId_idx").on(table.refreshId),
  ],
);

export const baOauthConsent = authSchema.table(
  "ba_oauth_consent",
  {
    id: uuid("id").default(sql`pg_catalog.gen_random_uuid()`).primaryKey(),
    clientId: text("client_id")
      .notNull()
      .references(() => baOauthClient.clientId, { onDelete: "cascade" }),
    userId: uuid("user_id").references(() => baUser.id, {
      onDelete: "cascade",
    }),
    referenceId: text("reference_id"),
    resources: text("resources").array(),
    requestedUserInfoClaims: text("requested_user_info_claims").array(),
    scopes: text("scopes").array().notNull(),
    createdAt: timestamp("created_at", { withTimezone: true }).notNull(),
    updatedAt: timestamp("updated_at", { withTimezone: true }).notNull(),
  },
  (table) => [
    index("baOauthConsent_clientId_idx").on(table.clientId),
    index("baOauthConsent_userId_idx").on(table.userId),
  ],
);

export const baOauthClientAssertion = authSchema.table("ba_oauth_client_assertion", {
  id: uuid("id").default(sql`pg_catalog.gen_random_uuid()`).primaryKey(),
  expiresAt: timestamp("expires_at", { withTimezone: true }).notNull(),
});

export const baRateLimit = authSchema.table("ba_rate_limit", {
  id: uuid("id").default(sql`pg_catalog.gen_random_uuid()`).primaryKey(),
  key: text("key").notNull().unique(),
  count: integer("count").notNull(),
  lastRequest: bigint("last_request", { mode: "number" }).notNull(),
});

export const baUserRelations = relations(baUser, ({ many }) => ({
  baSessions: many(baSession),
  baAccounts: many(baAccount),
  baOauthClients: many(baOauthClient),
  baOauthRefreshTokens: many(baOauthRefreshToken),
  baOauthAccessTokens: many(baOauthAccessToken),
  baOauthConsents: many(baOauthConsent),
}));

export const baSessionRelations = relations(baSession, ({ one, many }) => ({
  baUser: one(baUser, {
    fields: [baSession.userId],
    references: [baUser.id],
  }),
  baOauthRefreshTokens: many(baOauthRefreshToken),
  baOauthAccessTokens: many(baOauthAccessToken),
}));

export const baAccountRelations = relations(baAccount, ({ one }) => ({
  baUser: one(baUser, {
    fields: [baAccount.userId],
    references: [baUser.id],
  }),
}));

export const baOauthClientRelations = relations(baOauthClient, ({ one, many }) => ({
  baUser: one(baUser, {
    fields: [baOauthClient.userId],
    references: [baUser.id],
  }),
  baOauthClientResources: many(baOauthClientResource),
  baOauthRefreshTokens: many(baOauthRefreshToken),
  baOauthAccessTokens: many(baOauthAccessToken),
  baOauthConsents: many(baOauthConsent),
}));

export const baOauthResourceRelations = relations(baOauthResource, ({ many }) => ({
  baOauthClientResources: many(baOauthClientResource),
}));

export const baOauthClientResourceRelations = relations(baOauthClientResource, ({ one }) => ({
  baOauthClient: one(baOauthClient, {
    fields: [baOauthClientResource.clientId],
    references: [baOauthClient.clientId],
  }),
  baOauthResource: one(baOauthResource, {
    fields: [baOauthClientResource.resourceId],
    references: [baOauthResource.identifier],
  }),
}));

export const baOauthRefreshTokenRelations = relations(baOauthRefreshToken, ({ one, many }) => ({
  baOauthClient: one(baOauthClient, {
    fields: [baOauthRefreshToken.clientId],
    references: [baOauthClient.clientId],
  }),
  baSession: one(baSession, {
    fields: [baOauthRefreshToken.sessionId],
    references: [baSession.id],
  }),
  baUser: one(baUser, {
    fields: [baOauthRefreshToken.userId],
    references: [baUser.id],
  }),
  baOauthAccessTokens: many(baOauthAccessToken),
}));

export const baOauthAccessTokenRelations = relations(baOauthAccessToken, ({ one }) => ({
  baOauthClient: one(baOauthClient, {
    fields: [baOauthAccessToken.clientId],
    references: [baOauthClient.clientId],
  }),
  baSession: one(baSession, {
    fields: [baOauthAccessToken.sessionId],
    references: [baSession.id],
  }),
  baUser: one(baUser, {
    fields: [baOauthAccessToken.userId],
    references: [baUser.id],
  }),
  baOauthRefreshToken: one(baOauthRefreshToken, {
    fields: [baOauthAccessToken.refreshId],
    references: [baOauthRefreshToken.id],
  }),
}));

export const baOauthConsentRelations = relations(baOauthConsent, ({ one }) => ({
  baOauthClient: one(baOauthClient, {
    fields: [baOauthConsent.clientId],
    references: [baOauthClient.clientId],
  }),
  baUser: one(baUser, {
    fields: [baOauthConsent.userId],
    references: [baUser.id],
  }),
}));
