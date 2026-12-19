import { AsyncLocalStorage } from "node:async_hooks";
import { createHmac, randomBytes, timingSafeEqual } from "node:crypto";
import type { Server } from "node:http";
import { fileURLToPath } from "node:url";
import {
  oauthProviderAuthServerMetadata,
  verifyOAuthQueryParams,
} from "@better-auth/oauth-provider";
import {
  type AuthNotification,
  createAuthCore,
  newPasswordMaxLength,
  upstreamProviderId,
} from "@kurrier/auth-core";
import { MODE_COOKIE, THEME_COOKIE, ThemeModeSchema, ThemeNameSchema } from "@kurrier/ui/themes";
import { fromNodeHeaders, toNodeHandler } from "better-auth/node";
import express, { type ErrorRequestHandler } from "express";
import { loadConfig } from "./config.js";
import { openDatabase } from "./database.js";
import { createEmailProofs } from "./email-proof.js";
import { browserLocale, type Locale, locale, type Messages, message } from "./i18n.js";
import {
  authLog,
  authLogging,
  logAuthRequest,
  logRequestFailure,
  markAuthFailure,
} from "./logging.js";
import { logoutConfirmationPolicy } from "./logout.js";
import { notificationSender } from "./notifications.js";
import { loadPresentation } from "./ui/config.js";
import { type Field, type Form, renderPage, type Screen } from "./ui/screens.js";

async function main() {
  const config = loadConfig(),
    presentation = loadPresentation(config.test),
    database = openDatabase(config);
  const log = authLog();
  try {
    await database.assertRuntime();
  } catch (error) {
    await database.close();
    throw error;
  }
  try {
    const notificationLanguage = new AsyncLocalStorage<Locale>();
    const deliver = await notificationSender(config, presentation.brand.name);
    const sendNotification = async (notification: AuthNotification) => {
      try {
        await deliver(notification, notificationLanguage.getStore() ?? presentation.defaultLocale);
      } catch {
        if (markAuthFailure())
          log.error("auth_notification_failed", {
            purpose: notification.purpose,
          });
        throw new Error("Auth notification delivery failed");
      }
    };
    const emailProofs = createEmailProofs(database);
    const signupProof = new AsyncLocalStorage<{
      ticket: string;
      query: string;
      consumed: boolean;
    }>();
    const proofCookie = config.test ? "auth_email_proof" : "__Host-auth_email_proof";
    const auth = createAuthCore({
      database: database.orm,
      config: {
        issuer: config.issuer,
        secret: config.secret,
        testMode: config.test,
        clientIpHeader: "x-kurrier-auth-client-ip",
        google: config.google,
        upstream: config.upstream,
      },
      sendNotification,
      async consumeSignupEmailProof(email, adapter) {
        const proof = signupProof.getStore();
        if (!proof) return undefined;
        const consumed = await emailProofs.consume(proof.ticket, proof.query, email, adapter);
        proof.consumed ||= consumed;
        return consumed;
      },
    });
    await auth.$context;
    const apiHandler = toNodeHandler(async (request) => {
      const response = await auth.handler(request);
      const url = new URL(request.url);
      if (
        request.method === "GET" &&
        url.pathname === "/api/auth/oauth2/end-session" &&
        response.headers.get("content-type")?.startsWith("text/html")
      ) {
        const clientId = url.searchParams.get("client_id");
        const redirect = url.searchParams.get("post_logout_redirect_uri");
        const [client] = clientId
          ? await database.sql`SELECT post_logout_redirect_uris FROM auth.ba_oauth_client WHERE client_id=${clientId} AND NOT disabled AND enable_end_session`
          : [];
        response.headers.set(
          "Content-Security-Policy",
          logoutConfirmationPolicy(redirect, client?.post_logout_redirect_uris ?? []),
        );
      }
      return response;
    });
    const app = express();
    app.disable("x-powered-by");
    app.set("trust proxy", config.trustedProxies);
    app.use(logAuthRequest);
    const sign = (text: string) => createHmac("sha256", config.secret).update(text).digest("hex");
    const formCookie = config.test ? "auth_form" : "__Host-auth_form";
    const cookies = (req: express.Request) =>
      new Map(
        (req.headers.cookie ?? "").split(";").map((part) => {
          const i = part.indexOf("=");
          return [part.slice(0, i).trim(), part.slice(i + 1)];
        }),
      );
    const lang = (req: express.Request): Locale =>
      locale(req.body?.lang) ??
      locale(req.query.lang) ??
      locale(cookies(req).get("auth_language")) ??
      locale(req.query.ui_locales) ??
      browserLocale(req.get("accept-language"), presentation.defaultLocale);
    const formNonces = new WeakMap<express.Request, string>();
    const token = (req: express.Request, res: express.Response, path: string) => {
      let nonce = formNonces.get(req) ?? cookies(req).get(formCookie);
      if (!nonce || !/^[a-f0-9]{64}$/.test(nonce)) {
        nonce = randomBytes(32).toString("hex");
        res.cookie(formCookie, nonce, {
          httpOnly: true,
          secure: !config.test,
          sameSite: "lax",
          path: "/",
          maxAge: 3600000,
        });
      }
      formNonces.set(req, nonce);
      const value = `${Math.floor(Date.now() / 1000) + 600}.${nonce}`;
      return `${value}.${sign(`form:${path}:${value}`)}`;
    };
    const validForm = (req: express.Request) => {
      const source = req.get("origin");
      if (source && source !== "null" && source !== config.issuer) return false;
      const value = req.body?.csrf;
      if (typeof value !== "string" || !/^\d{10}\.[a-f0-9]{64}\.[a-f0-9]{64}$/.test(value))
        return false;
      const [expiry, nonce, mac] = value.split(".");
      const now = Math.floor(Date.now() / 1000);
      if (
        !expiry ||
        !nonce ||
        !mac ||
        +expiry < now ||
        +expiry > now + 600 ||
        nonce !== cookies(req).get(formCookie)
      )
        return false;
      return timingSafeEqual(
        Buffer.from(mac, "hex"),
        Buffer.from(sign(`form:${req.path}:${expiry}.${nonce}`), "hex"),
      );
    };
    async function limited(key: string) {
      const hashed = sign(`requests:${key}`),
        window = Math.floor(Date.now() / 60000);
      const [row] =
        await database.sql`INSERT INTO auth.rate_limits(key,window_start,count) VALUES(${hashed},${window},1) ON CONFLICT(key) DO UPDATE SET window_start=EXCLUDED.window_start,count=CASE WHEN auth.rate_limits.window_start=EXCLUDED.window_start THEN auth.rate_limits.count+1 ELSE 1 END RETURNING count`;
      return !row || row.count > 200;
    }
    app.use((req, res, next) => {
      res.set({
        "Cache-Control": "no-store",
        "Referrer-Policy": "no-referrer",
        "X-Content-Type-Options": "nosniff",
        "X-Frame-Options": "DENY",
        "Content-Security-Policy":
          "default-src 'none'; style-src 'self'; font-src 'self'; script-src 'self'; connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'",
      });
      if (!config.test) res.set("Strict-Transport-Security", "max-age=31536000");
      if (req.url.length > 8192 || Number(req.headers["content-length"] ?? 0) > 16 * 1024) {
        res.status(413).end();
        return;
      }
      if (!["GET", "HEAD", "POST", "OPTIONS"].includes(req.method)) {
        res.status(405).end();
        return;
      }
      next();
    });
    app.get("/healthz", (_req, res) => res.json({ status: "up" }));
    app.get("/readyz", async (_req, res) => {
      try {
        await database.ready();
        res.json({ status: "ready" });
      } catch {
        res.status(503).json({ status: "unavailable" });
      }
    });
    app.use(async (req, res, next) => {
      const trusted = app.get("trust proxy fn") as (ip: string) => boolean;
      if (!trusted(req.socket.remoteAddress ?? "")) {
        delete req.headers["x-forwarded-host"];
        delete req.headers["x-forwarded-proto"];
        delete req.headers["x-forwarded-for"];
      }
      if (
        (!config.test && !req.secure) ||
        req.get("host") !== new URL(config.issuer).host ||
        (req.headers["x-forwarded-host"] &&
          req.headers["x-forwarded-host"] !== new URL(config.issuer).host)
      ) {
        res.status(400).end();
        return;
      }
      delete req.headers["x-kurrier-auth-client-ip"];
      req.headers["x-kurrier-auth-client-ip"] = req.ip ?? req.socket.remoteAddress ?? "";
      if (await limited(req.ip ?? "unknown")) {
        res.set("Retry-After", "60").status(429).end();
        return;
      }
      next();
    });
    app.use((req, _res, next) => notificationLanguage.run(lang(req), next));
    const assets = fileURLToPath(new URL("./assets/", import.meta.url));
    app.get("/provider.js", (_req, res) => res.type("js").sendFile(`${assets}provider.js`));
    app.get("/style.css", (_req, res) => res.type("css").sendFile(`${assets}style.css`));
    app.get("/appearance.js", (_req, res) => res.type("js").sendFile(`${assets}appearance.js`));
    app.use(
      "/assets",
      express.static(assets, {
        dotfiles: "deny",
        index: false,
        redirect: false,
      }),
    );

    const metadata = oauthProviderAuthServerMetadata(auth);
    app.get("/.well-known/oauth-authorization-server/api/auth", async (req, res) => {
      const result = await metadata(new Request(config.issuer + req.originalUrl));
      res
        .status(result.status)
        .type("json")
        .send(await result.text());
    });
    app.post("/client/email-proof", express.json({ limit: "4kb" }), async (req, res) => {
      if (req.get("origin") || req.get("cookie")) {
        res.status(403).end();
        return;
      }
      await database.ready();
      const ticket = await emailProofs.issue(req.get("authorization"), req.body);
      if (!ticket) {
        res.status(401).json({ error: "invalid_email_proof_request" });
        return;
      }
      res.json({ ticket });
    });
    const apiPaths = new Set([
      "/get-session",
      "/sign-up/email",
      "/sign-in/email",
      "/sign-in/social",
      "/verify-email",
      "/send-verification-email",
      "/request-password-reset",
      "/reset-password",
      "/sign-out",
      "/.well-known/openid-configuration",
      "/jwks",
      "/oauth2/authorize",
      "/oauth2/token",
      "/oauth2/userinfo",
      "/oauth2/consent",
      "/oauth2/end-session",
      "/oauth2/end-session/confirm",
      "/oauth2/revoke",
      "/oauth2/introspect",
    ]);
    app.get("/api/auth/error", (_req, res) => res.redirect(303, "/sign-in?failed=1"));
    app.all("/api/auth/*splat", async (req, res) => {
      const endpoint = req.path.slice("/api/auth".length);
      if (endpoint === "/oauth2/authorize") {
        const scope = typeof req.query.scope === "string" ? req.query.scope.split(" ") : [];
        if (
          !scope.includes("openid") ||
          scope.some((s) => !["openid", "profile", "email"].includes(s))
        ) {
          res.status(400).json({ error: "invalid_scope" });
          return;
        }
        if (
          req.method !== "GET" ||
          [req.query.state, req.query.nonce].some(
            (v) => typeof v !== "string" || v.length < 16 || v.length > 256,
          )
        ) {
          res.status(400).json({ error: "invalid_request" });
          return;
        }
        if (req.query.email_proof !== undefined) {
          const url = new URL(req.originalUrl, config.issuer);
          const tickets = url.searchParams.getAll("email_proof");
          const ticket = tickets[0] ?? "";
          if (
            tickets.length !== 1 ||
            ticket.length > 100 ||
            !(await emailProofs.load(ticket, url.searchParams.toString()))
          ) {
            res.status(400).end();
            return;
          }
          res.cookie(proofCookie, ticket, {
            httpOnly: true,
            secure: !config.test,
            sameSite: "lax",
            path: "/",
            maxAge: 300000,
          });
          url.searchParams.delete("email_proof");
          url.searchParams.set("email_proof_intent", "1");
          req.url = url.pathname + url.search;
          req.originalUrl = req.url;
        }
        // ui_locales seeds a fresh sign-in; a local language choice then
        // survives signed continuations without altering protocol state.
        const requested = locale(req.query.ui_locales);
        if (requested && !req.query.sig && !req.query.ba_param) {
          res.cookie("auth_language", requested, {
            httpOnly: true,
            secure: !config.test,
            sameSite: "lax",
            path: "/",
            maxAge: 31536000000,
          });
        }
      }

      if (
        !apiPaths.has(endpoint) &&
        !/^\/callback\/[a-zA-Z0-9_-]+$/.test(endpoint) &&
        !/^\/reset-password\/[a-zA-Z0-9_-]+$/.test(endpoint)
      ) {
        res.status(404).end();
        return;
      }
      await database.ready();
      await apiHandler(req, res);
    });
    app.use(
      express.urlencoded({
        extended: false,
        limit: "16kb",
        parameterLimit: 12,
      }),
    );
    async function signedQuery(req: express.Request) {
      const params = new URL(req.originalUrl, config.issuer).searchParams;
      if (!params.has("sig") && !params.has("ba_param")) return "";
      const names = new Set(["sig", "ba_param", ...params.getAll("ba_param")]);
      const query = new URLSearchParams([...params].filter(([key]) => names.has(key))).toString();
      if (!(await verifyOAuthQueryParams(query, (await auth.$context).secret))) return null;
      return query;
    }
    async function restartEmailProof(req: express.Request, res: express.Response, query: string) {
      const ticket = cookies(req).get(proofCookie) ?? "";
      const proof = await emailProofs.load(ticket, query);
      if (!proof) return false;
      // The independently valid server proof supplies every authorization coordinate;
      // no expired or tampered signature is accepted or edited.
      const { email: _email, ...coordinates } = proof;
      const continuation = new URLSearchParams(coordinates);
      continuation.set("email_proof", ticket);
      continuation.set("prompt", req.path === "/sign-up" ? "create" : "login");
      continuation.set("ui_locales", lang(req));
      res.redirect(303, `/api/auth/oauth2/authorize?${continuation}`);
      return true;
    }
    function render(
      req: express.Request,
      res: express.Response,
      title: keyof Messages,
      content: Pick<Screen, "forms"> &
        Partial<
          Pick<Screen, "error" | "help" | "notice" | "account" | "consent" | "continueSignIn">
        >,
      query = "",
    ) {
      const language = lang(req);
      res.cookie("auth_language", language, {
        httpOnly: true,
        secure: !config.test,
        sameSite: "lax",
        path: "/",
        maxAge: 31536000000,
      });
      const signed = new URLSearchParams(query);
      const selectedTheme = ThemeNameSchema.safeParse(
        signed.get("ui_theme") ?? cookies(req).get(THEME_COOKIE),
      );
      const selectedMode = ThemeModeSchema.safeParse(
        signed.get("ui_mode") ?? cookies(req).get(MODE_COOKIE),
      );
      const theme = selectedTheme.success ? selectedTheme.data : presentation.theme;
      const mode = selectedMode.success ? selectedMode.data : presentation.mode;
      for (const [name, value] of [
        [THEME_COOKIE, theme],
        [MODE_COOKIE, mode],
      ] as const) {
        res.cookie(name, value, {
          httpOnly: true,
          secure: !config.test,
          sameSite: "lax",
          path: "/",
          maxAge: 31536000000,
        });
      }
      res.type("html").send(
        renderPage({
          presentation,
          language,
          title,
          path: req.path,
          query,
          theme,
          mode,
          ...content,
        }),
      );
    }
    function fields(
      language: Locale,
      values: Record<string, string>,
      names: ("name" | "email" | "password")[],
      newPassword = true,
    ): Field[] {
      return names.map((name) => ({
        name,
        label: message(language, name),
        type: name === "password" ? "password" : name === "email" ? "email" : "text",
        ...(name === "password"
          ? {
              minLength: newPassword ? 12 : 1,
              ...(newPassword ? { maxLength: newPasswordMaxLength } : {}),
              autoComplete: newPassword ? "new-password" : "current-password",
            }
          : {
              maxLength: name === "email" ? 320 : 100,
              autoComplete: name === "email" ? "email" : "name",
              value: values[name] ?? "",
            }),
      }));
    }
    function form(
      req: express.Request,
      res: express.Response,
      action: string,
      controls: Field[],
      label: keyof Messages,
      query = "",
      hidden: Record<string, string> = {},
    ): Form {
      return {
        action,
        csrf: token(req, res, action),
        query,
        fields: controls,
        submit: message(lang(req), label),
        hidden,
      };
    }
    async function screen(
      req: express.Request,
      res: express.Response,
      error: keyof Messages | false = false,
      values: Record<string, string> = {},
    ) {
      const language = lang(req),
        query = values.oauth_query ?? (await signedQuery(req));
      if (query === null) {
        const raw = new URL(req.originalUrl, config.issuer).searchParams.toString();
        if (await restartEmailProof(req, res, raw)) return;
        res.status(400);
        render(req, res, "signIn", {
          forms: [],
          error: "authorizationExpired",
        });
        return;
      }
      if (query) {
        const destination = new URLSearchParams(query).get("redirect_uri");
        if (destination)
          res.set(
            "Content-Security-Policy",
            "default-src 'none'; style-src 'self'; font-src 'self'; script-src 'self'; connect-src 'self'; form-action 'self' " +
              new URL(destination).origin +
              "; frame-ancestors 'none'; base-uri 'none'",
          );
      }
      if (req.path === "/sign-in" && query) {
        const authorization = new URLSearchParams(query);
        const prompts = (authorization.get("prompt") ?? "").split(/\s+/);
        if (prompts.includes("create")) {
          // Choosing sign-in completes the account-creation interaction.
          // Restart through the provider to validate and sign a fresh request;
          // never edit or reuse the old signature with modified parameters.
          for (const key of ["sig", "exp", "ba_param", "ba_iat", "ba_pl"])
            authorization.delete(key);
          authorization.set(
            "prompt",
            [...new Set([...prompts.filter((p) => p && p !== "create"), "login"])].join(" "),
          );
          res.redirect(303, `/api/auth/oauth2/authorize?${authorization}`);
          return;
        }
      }
      if (req.path === "/sign-in" && new URLSearchParams(query).get("email_proof_intent") === "1") {
        const proof = await emailProofs.load(cookies(req).get(proofCookie) ?? "", query);
        if (!proof) {
          render(req, res, "signIn", { forms: [], error: "emailProofExpired" });
          return;
        }
        if (await emailProofs.claimable(proof.email)) {
          res.redirect(303, `/sign-up?${query}`);
          return;
        }
        values = { email: proof.email, ...values };
      }
      if (req.path === "/" && !config.test) {
        render(req, res, "service", { forms: [] });
        return;
      }
      if (["/account", "/consent"].includes(req.path)) {
        const session = await auth.api.getSession({
          headers: fromNodeHeaders(req.headers),
        });
        if (!session) {
          res.redirect(303, `/sign-in${query ? `?${query}` : ""}`);
          return;
        }
        if (req.path === "/account") {
          render(req, res, "account", {
            account: { email: session.user.email, id: session.user.id },
            forms: [form(req, res, "/sign-out", [], "logout")],
          });
          return;
        }
        if (!query) {
          res.status(400).end();
          return;
        }
        const signed = new URLSearchParams(query),
          clientId = signed.get("client_id");
        if (!clientId) {
          res.status(400).end();
          return;
        }
        const client = await auth.api.getOAuthClientPublic({
          headers: fromNodeHeaders(req.headers),
          query: { client_id: clientId },
        });
        const destination = new URL(signed.get("redirect_uri") ?? "");
        const allow = form(req, res, "/consent", [], "allow", query, {
          accept: "true",
        });
        const deny = {
          ...form(req, res, "/consent", [], "deny", query, { accept: "false" }),
          secondary: true,
        };
        render(
          req,
          res,
          "allow",
          {
            consent: {
              client: client.client_name ?? clientId,
              destination: destination.host,
              scopes: (signed.get("scope") ?? "").split(/\s+/),
            },
            forms: [allow, deny],
          },
          query,
        );
        return;
      }
      const outcomes = {
        "/signed-out": { title: "logout", notice: "signedOut" },
        "/sent": { title: "send", notice: "checkMail" },
        "/saved": { title: "reset", notice: "saved" },
      } as const;
      const outcome = outcomes[req.path as keyof typeof outcomes];
      if (outcome) {
        render(req, res, outcome.title, { forms: [], notice: outcome.notice });
        return;
      }
      if (req.path === "/verified") {
        render(req, res, "verify", { forms: [], continueSignIn: true }, query);
        return;
      }
      let title: keyof Messages = "signIn",
        forms: Form[] = [],
        help: (keyof Messages)[] = [];
      if (req.path === "/sign-up") {
        title = "signUp";
        help = ["passwordHelp"];
        const isProofSignup = new URLSearchParams(query).get("email_proof_intent") === "1";
        const proof = isProofSignup
          ? await emailProofs.load(cookies(req).get(proofCookie) ?? "", query)
          : null;
        if (isProofSignup && !proof) {
          render(req, res, "signUp", { forms: [], error: "emailProofExpired" });
          return;
        }
        const controls = fields(language, proof ? { ...values, email: proof.email } : values, [
          "name",
          "email",
          "password",
        ]);
        if (proof) {
          const account = await emailProofs.accountState(proof.email);
          if (account === "existing") {
            res.redirect(303, `/sign-in?${query}`);
            return;
          }
          const claiming = account === "unverified";
          if (claiming) title = "claimAccount";
          help = [claiming ? "claimAccountHelp" : "confirmedSignup", "passwordHelp"];
          for (const field of controls) if (field.name === "email") field.readOnly = true;
        }
        forms = [form(req, res, req.path, controls, title, query)];
      } else if (["/verify", "/forgot-password"].includes(req.path)) {
        title = req.path === "/verify" ? "verify" : "reset";
        forms = [form(req, res, req.path, fields(language, values, ["email"]), "send", query)];
      } else if (req.path === "/reset-password") {
        title = "reset";
        const reset = typeof req.query.token === "string" ? req.query.token : (values.token ?? "");
        forms = [
          form(req, res, req.path, fields(language, values, ["password"]), title, "", {
            token: reset,
          }),
        ];
      } else {
        forms = [
          form(
            req,
            res,
            "/sign-in",
            fields(language, values, ["email", "password"], false),
            "signIn",
            query,
          ),
        ];
      }
      if (["/", "/sign-in", "/sign-up"].includes(req.path)) {
        for (const provider of [
          ...(config.google ? [{ id: "google", name: "Google" }] : []),
          ...(config.upstream
            ? [
                {
                  id: upstreamProviderId(config.upstream.issuer),
                  name: "OpenID Connect",
                },
              ]
            : []),
        ]) {
          forms.push({
            ...form(req, res, "/provider", [], "signIn", query, {
              provider: provider.id,
            }),
            submit: message(language, "provider", { provider: provider.name }),
            provider: true,
            secondary: true,
          });
        }
      }
      render(req, res, title, { forms, help, ...(error ? { error } : {}) }, query);
    }

    const pages = [
      "/",
      "/sign-in",
      "/sign-up",
      "/verify",
      "/forgot-password",
      "/reset-password",
      "/account",
      "/consent",
      "/verified",
      "/sent",
      "/saved",
      "/signed-out",
    ];
    for (const path of pages)
      app.get(path, async (req, res) => {
        await database.ready();
        await screen(req, res, req.query.failed === "1" ? "loginFailed" : false);
      });
    for (const path of [
      "/sign-in",
      "/sign-up",
      "/verify",
      "/forgot-password",
      "/reset-password",
      "/sign-out",
      "/consent",
      "/provider",
    ]) {
      app.post(path, async (req, res) => {
        if (!validForm(req)) {
          res.status(403).end();
          return;
        }
        const value = (key: string) => (typeof req.body[key] === "string" ? req.body[key] : "");
        const query = value("oauth_query");
        if (query && !(await verifyOAuthQueryParams(query, (await auth.$context).secret))) {
          if (await restartEmailProof(req, res, query)) return;
          res.status(400);
          render(req, res, "signIn", {
            forms: [],
            error: "authorizationExpired",
          });
          return;
        }
        let endpoint = "",
          body: Record<string, unknown> = {};
        const email = value("email"),
          password = value("password");
        if (path === "/sign-in") {
          endpoint = "/sign-in/email";
          body = {
            email,
            password,
            callbackURL: `${config.issuer}/account`,
            ...(query ? { oauth_query: query } : {}),
          };
        } else if (path === "/sign-up") {
          endpoint = "/sign-up/email";
          body = {
            email,
            password,
            name: value("name"),
            callbackURL: `${config.issuer}/verified${query ? `?${query}` : ""}`,
          };
        } else if (path === "/verify") {
          endpoint = "/send-verification-email";
          body = {
            email,
            callbackURL: `${config.issuer}/verified${query ? `?${query}` : ""}`,
          };
        } else if (path === "/forgot-password") {
          endpoint = "/request-password-reset";
          body = { email, redirectTo: `${config.issuer}/reset-password` };
        } else if (path === "/reset-password") {
          endpoint = "/reset-password";
          body = { token: value("token"), newPassword: password };
        } else if (path === "/sign-out") {
          endpoint = "/sign-out";
        } else if (path === "/consent") {
          endpoint = "/oauth2/consent";
          body = { oauth_query: query, accept: value("accept") === "true" };
        } else if (path === "/provider") {
          const provider = value("provider"),
            allowed = [
              ...(config.google ? ["google"] : []),
              ...(config.upstream ? [upstreamProviderId(config.upstream.issuer)] : []),
            ];
          if (!allowed.includes(provider)) {
            res.status(400).end();
            return;
          }
          endpoint = "/sign-in/social";
          body = {
            provider,
            callbackURL: `${config.issuer}/account`,
            ...(query ? { oauth_query: query } : {}),
          };
        }
        const headers = fromNodeHeaders(req.headers);
        headers.set("Origin", config.issuer);
        headers.set("Content-Type", "application/json");
        headers.delete("Content-Length");
        const ticket = cookies(req).get(proofCookie) ?? "";
        const proofSignup =
          path === "/sign-up" && new URLSearchParams(query).get("email_proof_intent") === "1";
        if (proofSignup) {
          const proof = await emailProofs.load(ticket, query);
          if (!proof || proof.email !== email.trim().toLowerCase()) {
            render(req, res, "signUp", {
              forms: [],
              error: "emailProofExpired",
            });
            return;
          }
        }
        const invoke = () =>
          auth.handler(
            new Request(`${config.issuer}/api/auth${endpoint}`, {
              method: "POST",
              headers,
              body: JSON.stringify(body),
            }),
          );
        const proofUse = { ticket, query, consumed: false };
        const response = await (proofSignup ? signupProof.run(proofUse, invoke) : invoke());
        for (const cookie of response.headers.getSetCookie()) res.append("Set-Cookie", cookie);
        const redirect = response.headers.get("location");
        if (response.status >= 300 && response.status < 400 && redirect) {
          res.redirect(303, redirect);
          return;
        }
        if (!response.ok) {
          if (response.status < 500)
            log.info("auth.operation.rejected", {
              code: response.status === 429 ? "rate_limited" : "credentials_or_validation",
            });
          const throttled = response.status === 429;
          if (throttled) res.set("Retry-After", response.headers.get("retry-after") ?? "60");
          if (response.status >= 500 && markAuthFailure()) {
            log.error("auth_operation_unavailable", {});
          }
          res.status(throttled ? 429 : response.status >= 500 ? 503 : 200);
          await screen(
            req,
            res,
            throttled ? "limited" : path === "/sign-in" ? "loginFailed" : "invalid",
            {
              email,
              name: value("name"),
              token: value("token"),
              oauth_query: query,
            },
          );
          return;
        }

        if (proofSignup) {
          // The normal SDK request above enforces signup/password quotas and validation
          // before a deliberate claim can replace unverified credentials.
          if (await emailProofs.claimable(email.trim().toLowerCase())) {
            const { password: passwords } = await auth.$context;
            const hash = await passwords.hash(password);
            const claimed = await emailProofs.claim(
              ticket,
              query,
              email,
              value("name"),
              hash,
              (previous) => passwords.verify({ hash: previous, password }),
            );
            if (claimed === "password-reused") {
              await screen(req, res, "claimPasswordNew", {
                email,
                name: value("name"),
                oauth_query: query,
              });
              return;
            }
            if (claimed !== "claimed") {
              render(req, res, "claimAccount", {
                forms: [],
                error: "emailProofExpired",
              });
              return;
            }
            proofUse.consumed = true;
          }
          if (!proofUse.consumed && !(await emailProofs.consume(ticket, query, email))) {
            render(req, res, "signUp", {
              forms: [],
              error: "emailProofExpired",
            });
            return;
          }
          // Signup was verified by the one-use server proof, not a browser flag.
          const signedIn = await auth.handler(
            new Request(`${config.issuer}/api/auth/sign-in/email`, {
              method: "POST",
              headers,
              body: JSON.stringify({ email, password }),
            }),
          );
          for (const cookie of signedIn.headers.getSetCookie()) res.append("Set-Cookie", cookie);
          if (!signedIn.ok) {
            if (signedIn.status < 500)
              log.info("auth.operation.rejected", {
                code: signedIn.status === 429 ? "rate_limited" : "credentials_or_validation",
              });
            if (signedIn.status === 429)
              res.set(
                "Retry-After",
                signedIn.headers.get("retry-after") ??
                  signedIn.headers.get("x-retry-after") ??
                  "60",
              );
            if (signedIn.status >= 500 && markAuthFailure()) {
              log.error("auth_operation_unavailable", {});
            }
            res.status(signedIn.status === 429 ? 429 : signedIn.status >= 500 ? 503 : 200);
            await screen(req, res, "loginFailed", {
              email,
              oauth_query: query,
            });
            return;
          }
          res.clearCookie(proofCookie, {
            httpOnly: true,
            secure: !config.test,
            sameSite: "lax",
            path: "/",
          });
          const continuation = new URLSearchParams(query);
          for (const key of ["sig", "exp", "ba_param", "ba_iat", "ba_pl"]) continuation.delete(key);
          const prompts = (continuation.get("prompt") ?? "")
            .split(/\s+/)
            .filter((p) => p && p !== "create" && p !== "login");
          if (prompts.length) continuation.set("prompt", prompts.join(" "));
          else continuation.delete("prompt");
          res.redirect(303, `/api/auth/oauth2/authorize?${continuation}`);
          return;
        }
        const result: unknown = await response.json();
        if (
          result &&
          typeof result === "object" &&
          "url" in result &&
          typeof result.url === "string" &&
          (path === "/sign-in" || path === "/provider" || path === "/consent")
        ) {
          if (path === "/provider") {
            res.json({ url: result.url });
            return;
          }
          res.redirect(303, result.url);
          return;
        }
        res.redirect(
          303,
          path === "/sign-out"
            ? "/signed-out"
            : path === "/reset-password"
              ? "/saved"
              : ["/sign-up", "/verify", "/forgot-password"].includes(path)
                ? "/sent"
                : "/account",
        );
      });
    }
    app.use((_req, res) => {
      res.status(404).end();
    });
    const fail: ErrorRequestHandler = (error, _req, res, _next) => {
      logRequestFailure(error);
      if (!res.headersSent) res.status(503).end();
    };
    app.use(fail);
    const server: Server = await new Promise<Server>((resolve, reject) => {
      const instance = app.listen(config.port, config.host, () => {
        log.info("auth_ready", {});
        resolve(instance);
      });
      instance.once("error", reject);
    });
    server.requestTimeout = 15000;
    server.headersTimeout = 10000;
    server.keepAliveTimeout = 5000;
    let stopping = false;
    async function shutdown() {
      if (stopping) return;
      stopping = true;
      const force = setTimeout(() => server.closeAllConnections(), 5000);
      force.unref();
      await new Promise<void>((resolve) => server.close(() => resolve()));
      clearTimeout(force);
      await database.close();
      log.info("auth_stopped", {});
      try {
        await authLogging().close({ timeoutMs: 2000 });
      } catch {
        /* Best effort diagnostics shutdown. */
      }
    }
    for (const signal of ["SIGINT", "SIGTERM"] as const)
      process.on(signal, () => {
        void shutdown().catch(() => {
          process.exitCode = 1;
        });
      });
  } catch (error) {
    await database.close();
    throw error;
  }
}
main().catch(async (error: unknown) => {
  const allowed = [
    "28P01",
    "42501",
    "42P01",
    "ECONNREFUSED",
    "ENOTFOUND",
    "ETIMEDOUT",
    "EADDRINUSE",
  ] as const;
  const code =
    error instanceof Error && "code" in error
      ? allowed.find((value) => value === error.code)
      : undefined;
  authLog().error("auth_startup_failed", { code: code ?? "unavailable" });
  try {
    await authLogging().close({ timeoutMs: 2000 });
  } catch {
    /* Best effort diagnostics shutdown. */
  }
  process.exitCode = 1;
});
