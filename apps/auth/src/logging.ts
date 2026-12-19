import { AsyncLocalStorage } from "node:async_hooks";
import { randomUUID } from "node:crypto";
import { defineEvents, reportHttpFailure } from "@betalab/logging/node";
import { createServiceLogging } from "@kurrier/logging/node";
import type { RequestHandler } from "express";
import { z } from "zod";

const empty = z.object({}).strict();
const events = defineEvents({
  auth_ready: empty,
  auth_stopped: empty,
  auth_operation_unavailable: empty,
  "auth.operation.rejected": z
    .object({ code: z.enum(["credentials_or_validation", "rate_limited"]) })
    .strict(),
  request_unavailable: empty,
  auth_notification_failed: z
    .object({ purpose: z.enum(["verify-email", "reset-password"]) })
    .strict(),
  auth_startup_failed: z
    .object({
      code: z.enum([
        "28P01",
        "42501",
        "42P01",
        "ECONNREFUSED",
        "ENOTFOUND",
        "ETIMEDOUT",
        "EADDRINUSE",
        "unavailable",
      ]),
    })
    .strict(),
  "auth.request.completed": z
    .object({
      status: z.number().int().min(100).max(599),
      outcome: z.enum(["served", "redirected", "rejected", "unavailable"]),
    })
    .strict(),
});
let runtime: ReturnType<typeof createServiceLogging> | undefined;
export function authLogging() {
  if (!runtime) runtime = createServiceLogging("auth");
  return runtime;
}
export const authLog = () => authLogging().logger.forEvents(events);
const requestState = new AsyncLocalStorage<{ failureRecorded: boolean }>();
export function markAuthFailure() {
  const state = requestState.getStore();
  if (state?.failureRecorded) return false;
  if (state) state.failureRecorded = true;
  return true;
}
export function logRequestFailure(error: unknown) {
  if (markAuthFailure()) {
    const runtime = authLogging();
    runtime.runWithContext(
      runtime.context().requestId ? {} : { requestId: randomUUID(), operation: "auth.http" },
      () => reportHttpFailure(runtime, error),
    );
  }
}
const operations: Record<string, string> = {
  "/sign-in": "sign_in",
  "/sign-up": "sign_up",
  "/provider": "provider",
  "/consent": "consent",
  "/verify": "verify_email",
  "/forgot-password": "recovery",
  "/reset-password": "reset_password",
  "/sign-out": "sign_out",
  "/api/auth/sign-in/email": "sign_in",
  "/api/auth/sign-up/email": "sign_up",
  "/api/auth/sign-in/social": "provider",
  "/api/auth/oauth2/authorize": "oauth_authorize",
  "/api/auth/oauth2/token": "oauth_token",
  "/api/auth/oauth2/userinfo": "userinfo",
  "/api/auth/oauth2/end-session": "oauth_end_session",
  "/api/auth/oauth2/end-session/confirm": "oauth_end_session_confirm",
  "/api/auth/verify-email": "verify_email",
  "/api/auth/request-password-reset": "recovery",
  "/api/auth/reset-password": "reset_password",
  "/api/auth/sign-out": "sign_out",
};
export const logAuthRequest: RequestHandler = (req, res, next) => {
  const operation =
    operations[req.path] ??
    (req.path.startsWith("/api/auth/callback/") ? "provider_callback" : undefined);
  if (!operation) {
    next();
    return;
  }
  const scope = {
    requestId: randomUUID(),
    operation: "auth." + operation,
    route: "/auth/" + operation,
  };
  const state = { failureRecorded: false };
  res.setHeader("X-Kurrier-Request-Id", scope.requestId);
  res.once("finish", () =>
    authLogging().runWithContext(scope, () => {
      if (res.statusCode >= 500 && !state.failureRecorded)
        authLog().error("request_unavailable", {});
      authLog().info("auth.request.completed", {
        status: res.statusCode,
        outcome:
          res.statusCode >= 500
            ? "unavailable"
            : res.statusCode >= 400
              ? "rejected"
              : res.statusCode >= 300
                ? "redirected"
                : "served",
      });
    }),
  );
  authLogging().runWithContext(scope, () => requestState.run(state, next));
};
