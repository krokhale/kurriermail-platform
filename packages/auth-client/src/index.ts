import * as oidc from "openid-client";
import { z } from "zod";

export type AuthClientConfig = {
  issuer: string;
  clientId: string;
  clientSecret: string;
  redirectUri: string;
  allowLoopbackHttp?: boolean;
};
export const flowSchema = z
  .object({
    state: z.string().min(20),
    nonce: z.string().min(20),
    verifier: z.string().min(40),
    locale: z.string().regex(/^[a-zA-Z-]+$/),
  })
  .strict();
export type AuthFlow = z.infer<typeof flowSchema>;
const identitySchema = z.object({
  sub: z.string().min(1),
  email: z.email(),
  email_verified: z.literal(true),
  name: z.string().optional(),
});
export class AuthClientError extends Error {
  constructor(readonly code = "AUTH_UNAVAILABLE") {
    super("Authentication is unavailable or could not be verified");
    this.name = "AuthClientError";
  }
}
function fixedUrl(value: string, allowHttp: boolean) {
  const url = new URL(value);
  if (
    url.username ||
    url.password ||
    url.search ||
    url.hash ||
    (url.protocol !== "https:" &&
      !(
        allowHttp &&
        url.protocol === "http:" &&
        ["127.0.0.1", "localhost", "[::1]"].includes(url.hostname)
      ))
  )
    throw new AuthClientError();
  return url;
}
export function createAuthClient(input: AuthClientConfig) {
  const issuer = fixedUrl(input.issuer, Boolean(input.allowLoopbackHttp));
  const callback = fixedUrl(input.redirectUri, Boolean(input.allowLoopbackHttp));
  let client: Promise<oidc.Configuration> | undefined;
  function configuration() {
    client ??= oidc
      .discovery(issuer, input.clientId, undefined, oidc.ClientSecretBasic(input.clientSecret), {
        algorithm: "oidc",
        timeout: 10,
        ...(issuer.protocol === "http:" ? { execute: [oidc.allowInsecureRequests] } : {}),
      })
      .catch(() => {
        client = undefined;
        throw new AuthClientError("AUTH_DISCOVERY_UNAVAILABLE");
      });
    return client;
  }
  return {
    async begin(locale: string, signup = false) {
      const flow = flowSchema.parse({
        locale,
        state: oidc.randomState(),
        nonce: oidc.randomNonce(),
        verifier: oidc.randomPKCECodeVerifier(),
      });
      const url = oidc.buildAuthorizationUrl(await configuration(), {
        redirect_uri: callback.href,
        scope: "openid profile email",
        state: flow.state,
        nonce: flow.nonce,
        code_challenge: await oidc.calculatePKCECodeChallenge(flow.verifier),
        code_challenge_method: "S256",
        ui_locales: locale,
        ...(signup ? { prompt: "create" } : {}),
      });
      return { url: url.href, flow };
    },
    async logoutUrl(state: string) {
      const config = await configuration();
      return oidc.buildEndSessionUrl(config, {
        client_id: input.clientId,
        post_logout_redirect_uri: `${callback.origin}/api/auth/signed-out`,
        state,
      }).href;
    },
    async complete(currentUrl: URL, untrustedFlow: unknown) {
      try {
        if (currentUrl.origin !== callback.origin || currentUrl.pathname !== callback.pathname)
          throw new AuthClientError("AUTH_CALLBACK_ORIGIN");
        const flow = flowSchema.parse(untrustedFlow);
        const config = await configuration();
        const tokens = await oidc.authorizationCodeGrant(
          config,
          currentUrl,
          {
            expectedState: flow.state,
            expectedNonce: flow.nonce,
            pkceCodeVerifier: flow.verifier,
            idTokenExpected: true,
          },
          { redirect_uri: callback.href },
        );
        const claims = tokens.claims();
        if (!claims || claims.iss !== issuer.href) throw new AuthClientError("AUTH_ISSUER");
        const info = identitySchema.parse(
          await oidc.fetchUserInfo(config, tokens.access_token, claims.sub),
        );
        return {
          authIssuer: issuer.href,
          authSubject: info.sub,
          email: info.email.toLowerCase(),
          name: info.name ?? info.email,
          locale: flow.locale,
        };
      } catch (error) {
        if (error instanceof AuthClientError) throw error;
        const code =
          error &&
          typeof error === "object" &&
          "code" in error &&
          typeof error.code === "string" &&
          /^[A-Z0-9_]{1,80}$/.test(error.code)
            ? error.code
            : error instanceof z.ZodError
              ? "AUTH_IDENTITY_INVALID"
              : "AUTH_UNAVAILABLE";
        throw new AuthClientError(code);
      }
    },
  };
}
