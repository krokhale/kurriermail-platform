import { createHash } from "node:crypto";
import { drizzleAdapter } from "@better-auth/drizzle-adapter";
import { oauthProvider } from "@better-auth/oauth-provider";
import argon2 from "argon2";
import { betterAuth, getCurrentAdapter } from "better-auth";
import { APIError, createAuthMiddleware, getSessionFromCtx } from "better-auth/api";
import { genericOAuth, jwt } from "better-auth/plugins";
import { eq } from "drizzle-orm";
import type { PostgresJsDatabase } from "drizzle-orm/postgres-js";
import { decodeJwt } from "jose";
import { z } from "zod";
import * as schema from "./schema.js";

const sessionLifetime = 8 * 60 * 60;
export const newPasswordMaxLength = 128;
const signInPasswordMaxLength = 16 * 1024;

const credential = z
  .object({ clientId: z.string().min(1), clientSecret: z.string().min(1) })
  .strict();
const configSchema = z
  .object({
    issuer: z.url(),
    secret: z.string().min(32),
    testMode: z.boolean().default(false),
    clientIpHeader: z.literal("x-kurrier-auth-client-ip").optional(),
    google: credential.optional(),
    upstream: credential.extend({ issuer: z.url() }).optional(),
  })
  .strict();

export type AuthCoreConfig = z.input<typeof configSchema>;
export type AuthNotification = {
  purpose: "verify-email" | "reset-password";
  to: string;
  url: string;
};
export type AuthDatabase = PostgresJsDatabase<typeof schema>;
export type AuthProofAdapter = Awaited<ReturnType<typeof getCurrentAdapter>>;

export function upstreamProviderId(issuer: string) {
  return `oidc-${createHash("sha256").update(new URL(issuer).href).digest("hex")}`;
}

export function createAuthCore(input: {
  database: AuthDatabase;
  config: AuthCoreConfig;
  sendNotification: (notification: AuthNotification) => Promise<void>;
  consumeSignupEmailProof?: (
    email: string,
    adapter: AuthProofAdapter,
  ) => Promise<boolean | undefined>;
}) {
  // Never put Zod input values (which may contain credentials) in diagnostics.
  const parsed = configSchema.safeParse(input.config);
  if (!parsed.success) throw new Error("Invalid Auth core configuration");
  const config = parsed.data;
  const issuer = new URL(config.issuer);
  const loopback = ["localhost", "127.0.0.1", "[::1]"].includes(issuer.hostname);
  if (
    issuer.username ||
    issuer.password ||
    issuer.search ||
    issuer.hash ||
    issuer.pathname !== "/" ||
    (issuer.protocol !== "https:" &&
      !(
        config.testMode &&
        process.env.NODE_ENV === "test" &&
        loopback &&
        issuer.protocol === "http:"
      )) ||
    (config.testMode && (process.env.NODE_ENV !== "test" || !loopback))
  ) {
    throw new Error("Auth issuer requires a fixed HTTPS origin; HTTP is test-only loopback");
  }
  const upstream = config.upstream;
  if (upstream) {
    const url = new URL(upstream.issuer);
    if (url.protocol !== "https:" || url.username || url.password || url.search || url.hash) {
      throw new Error("Upstream OIDC requires an explicit HTTPS issuer");
    }
  }
  const origin = issuer.origin;
  const requireEnabledUser = async (userId: string, adapter?: AuthProofAdapter) => {
    const user = adapter
      ? await adapter.findOne<typeof schema.baUser.$inferSelect>({
          model: "user",
          where: [{ field: "id", value: userId }],
        })
      : (
          await input.database
            .select({
              enabled: schema.baUser.enabled,
              emailVerified: schema.baUser.emailVerified,
              legacyPasswordLogin: schema.baUser.legacyPasswordLogin,
            })
            .from(schema.baUser)
            .where(eq(schema.baUser.id, userId))
            .limit(1)
        )[0];
    if (!user?.enabled) throw new APIError("UNAUTHORIZED", { message: "Account unavailable" });
    return user;
  };
  return betterAuth({
    appName: "Kurrier Auth",
    baseURL: origin,
    basePath: "/api/auth",
    secret: config.secret,
    database: drizzleAdapter(input.database, {
      provider: "pg",
      schema,
      schemaName: "auth",
      transaction: true,
    }),
    telemetry: { enabled: false },
    logger: { disabled: true },
    trustedOrigins: [origin],
    disabledPaths: [
      "/token",
      "/link-social",
      "/unlink-account",
      "/change-email",
      "/change-password",
      "/set-password",
      "/delete-user",
      "/get-access-token",
      "/refresh-token",
    ],
    advanced: {
      disableOriginCheck: false,
      disableCSRFCheck: false,
      database: { generateId: "uuid" },
      cookiePrefix: "kurrier-auth",
      useSecureCookies: !config.testMode,
      ipAddress: {
        ipAddressHeaders: config.clientIpHeader ? [config.clientIpHeader] : [],
      },
      defaultCookieAttributes: {
        httpOnly: true,
        sameSite: "lax",
        secure: !config.testMode,
      },
    },
    user: {
      modelName: "baUser",
      additionalFields: {
        legacyPasswordLogin: {
          type: "boolean",
          defaultValue: false,
          input: false,
          returned: false,
        },
        enabled: {
          type: "boolean",
          defaultValue: true,
          input: false,
          returned: false,
        },
      },
    },
    databaseHooks: {
      user: {
        create: {
          before: async (user, ctx) => {
            if (ctx?.path !== "/sign-up/email") return;
            const verified = await input.consumeSignupEmailProof?.(
              user.email,
              await getCurrentAdapter(ctx.context.adapter),
            );
            if (verified === false)
              throw new APIError("BAD_REQUEST", {
                message: "Email ownership proof unavailable",
              });
            if (verified === true) return { data: { ...user, emailVerified: true } };
          },
        },
      },
      session: {
        create: {
          before: async (session, ctx) => {
            const adapter = ctx ? await getCurrentAdapter(ctx.context.adapter) : undefined;
            const user = await requireEnabledUser(session.userId, adapter);
            if (!user.emailVerified && !user.legacyPasswordLogin)
              throw new APIError("FORBIDDEN", {
                message: "Email verification required",
              });
            const path = ctx?.path?.replace(/\/+$/, "").toLowerCase();
            if (path === "/sign-in/email" && adapter && ctx) {
              // A claim may replace credentials while the SDK verifies an earlier snapshot.
              const credential = await adapter.findOne<typeof schema.baAccount.$inferSelect>({
                model: "account",
                where: [
                  { field: "userId", value: session.userId },
                  { field: "providerId", value: "credential" },
                  { field: "accountId", value: session.userId },
                ],
              });
              if (
                !credential?.password ||
                typeof ctx.body?.password !== "string" ||
                !(await ctx.context.password.verify({
                  hash: credential.password,
                  password: ctx.body.password,
                }))
              )
                throw new APIError("UNAUTHORIZED", {
                  message: "Account unavailable",
                });
            }
            if ((path?.startsWith("/callback/") || path === "/sign-in/social") && adapter && ctx) {
              const provider = path === "/sign-in/social" ? ctx.body?.provider : ctx.params?.id;
              const binding =
                typeof provider === "string" &&
                (await adapter.findOne({
                  model: "account",
                  where: [
                    { field: "userId", value: session.userId },
                    { field: "providerId", value: provider },
                  ],
                }));
              if (!binding)
                throw new APIError("UNAUTHORIZED", {
                  message: "Account unavailable",
                });
            }
            return {
              data: {
                ...session,
                expiresAt: new Date(
                  Math.min(
                    session.expiresAt.getTime(),
                    session.createdAt.getTime() + sessionLifetime * 1000,
                  ),
                ),
              },
            };
          },
        },
      },
    },
    hooks: {
      before: createAuthMiddleware(async (ctx) => {
        // The SDK shares its maximum with sign-in; pathless setPassword also supplies newPassword.
        const passwordPath = ctx.path.replace(/\/+$/, "").toLowerCase();
        const newPassword =
          passwordPath === "/sign-up/email" ? ctx.body?.password : ctx.body?.newPassword;
        if (typeof newPassword === "string" && newPassword.length > newPasswordMaxLength)
          throw new APIError("BAD_REQUEST", {
            code: "PASSWORD_TOO_LONG",
            message: "Password is too long",
          });

        const session = await getSessionFromCtx(ctx, {
          disableCookieCache: true,
          disableRefresh: true,
        });
        if (session) await requireEnabledUser(session.user.id);
      }),
    },
    session: {
      modelName: "baSession",
      expiresIn: sessionLifetime,
      freshAge: 5 * 60,
      disableSessionRefresh: true,
      storeSessionInDatabase: true,
      cookieCache: { enabled: false },
    },
    verification: { modelName: "baVerification" },
    account: {
      modelName: "baAccount",
      encryptOAuthTokens: true,
      accountLinking: { enabled: false },
    },
    rateLimit: {
      enabled: true,
      storage: "database",
      modelName: "baRateLimit",
      window: 60,
      max: 100,
      customRules: {
        "/sign-in/email": { window: 60, max: 5 },
        "/sign-up/email": { window: 60, max: 5 },
        "/request-password-reset": { window: 60, max: 1 },
        "/send-verification-email": { window: 60, max: 1 },
      },
    },
    emailAndPassword: {
      enabled: true,
      requireEmailVerification: false,
      autoSignIn: false,
      minPasswordLength: 12,
      maxPasswordLength: signInPasswordMaxLength,
      resetPasswordTokenExpiresIn: 15 * 60,
      revokeSessionsOnPasswordReset: true,
      password: {
        hash: (password) => argon2.hash(password),
        verify: async ({ hash, password }) => {
          try {
            return await argon2.verify(hash, password);
          } catch {
            return false;
          }
        },
      },
      sendResetPassword: async ({ user, url }) =>
        input.sendNotification({
          purpose: "reset-password",
          to: user.email,
          url,
        }),
    },
    emailVerification: {
      expiresIn: 15 * 60,
      sendOnSignUp: true,
      autoSignInAfterVerification: false,
      sendVerificationEmail: async ({ user, url }) => {
        if (user.emailVerified) return;
        await input.sendNotification({
          purpose: "verify-email",
          to: user.email,
          url,
        });
      },
    },
    socialProviders: config.google
      ? { google: { ...config.google, requireEmailVerification: true } }
      : {},
    plugins: [
      jwt({
        disableSettingJwtHeader: true,
        jwks: { keyPairConfig: { alg: "RS256", modulusLength: 3072 } },
        schema: { jwks: { modelName: "baJwks" } },
      }),
      oauthProvider({
        loginPage: "/sign-in",
        signup: { page: "/sign-up" },
        consentPage: "/consent",
        requireOpenId: true,
        scopes: ["openid", "profile", "email"],
        grantTypes: ["authorization_code"],
        codeExpiresIn: 60,
        accessTokenExpiresIn: 300,
        idTokenExpiresIn: 300,
        allowInsecureRedirectUri: (url) =>
          config.testMode &&
          url.protocol === "http:" &&
          ["127.0.0.1", "localhost", "[::1]"].includes(url.hostname),
        allowDynamicClientRegistration: false,
        allowUnauthenticatedClientRegistration: false,
        clientPrivileges: () => false,
        resourcePrivileges: () => false,
        resources: [],
        customUserInfoClaims: async ({ user }) => {
          await requireEnabledUser(user.id);
          return {};
        },
        customIdTokenClaims: async ({ user }) => {
          await requireEnabledUser(user.id);
          return {};
        },
        customAccessTokenClaims: async ({ user }) => {
          if (user) await requireEnabledUser(user.id);
          return {};
        },
        schema: {
          oauthClient: { modelName: "baOauthClient" },
          oauthRefreshToken: { modelName: "baOauthRefreshToken" },
          oauthAccessToken: { modelName: "baOauthAccessToken" },
          oauthConsent: { modelName: "baOauthConsent" },
          oauthResource: { modelName: "baOauthResource" },
          oauthClientResource: { modelName: "baOauthClientResource" },
          oauthClientAssertion: { modelName: "baOauthClientAssertion" },
        },
      }),
      ...(upstream
        ? [
            genericOAuth({
              config: [
                {
                  ...upstream,
                  providerId: upstreamProviderId(upstream.issuer),
                  accountSubject: ({ tokens }) => {
                    // Better Auth verifies signature/audience/nonce; pin the configured issuer too.
                    let claims: ReturnType<typeof decodeJwt>;
                    try {
                      claims = decodeJwt(tokens.idToken ?? "");
                    } catch {
                      throw new APIError("UNAUTHORIZED", {
                        message: "Upstream identity unavailable",
                      });
                    }
                    if (
                      claims.iss !== upstream.issuer ||
                      typeof claims.sub !== "string" ||
                      !claims.sub
                    ) {
                      throw new APIError("UNAUTHORIZED", {
                        message: "Upstream identity unavailable",
                      });
                    }
                    return claims.sub;
                  },
                  discoveryUrl: `${upstream.issuer.replace(/\/$/, "")}/.well-known/openid-configuration`,
                  requireIdTokenVerification: true,
                  requireEmailVerification: true,
                  pkce: true,
                  scopes: ["openid", "profile", "email"],
                },
              ],
            }),
          ]
        : []),
    ],
  });
}
