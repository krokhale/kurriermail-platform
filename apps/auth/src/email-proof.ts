import { createHash, randomBytes, randomUUID, timingSafeEqual } from "node:crypto";
import type { AuthProofAdapter } from "@kurrier/auth-core";
import type { baOauthClient } from "@kurrier/auth-core/schema";
import { z } from "zod";
import type { Database } from "./database.js";

const authorization = z
  .object({
    client_id: z.string().regex(/^[a-zA-Z0-9_-]{3,80}$/),
    redirect_uri: z.url(),
    state: z.string().min(16).max(256),
    nonce: z.string().min(16).max(256),
    code_challenge: z.string().regex(/^[A-Za-z0-9_-]{43}$/),
    code_challenge_method: z.literal("S256"),
    response_type: z.literal("code"),
    scope: z.literal("openid profile email"),
  })
  .strict();
const request = authorization.extend({ email: z.email().max(254) });
type Client = Pick<
  typeof baOauthClient.$inferSelect,
  | "clientId"
  | "clientSecret"
  | "redirectUris"
  | "disabled"
  | "metadata"
  | "tokenEndpointAuthMethod"
  | "requirePKCE"
  | "grantTypes"
  | "responseTypes"
>;
const delegation = z.object({ email_ownership_proof: z.literal(true) });
const coordinates = authorization.keyof().options;
const digest = (value: string) => createHash("sha256").update(value).digest("base64url");
const same = (left: string, right: string) => {
  const a = Buffer.from(left),
    b = Buffer.from(right);
  return a.length === b.length && timingSafeEqual(a, b);
};
function ticketParts(ticket: string) {
  const match = /^([a-f0-9-]{36})\.([A-Za-z0-9_-]{43})$/.exec(ticket);
  if (!match?.[1] || !match[2] || !z.uuid().safeParse(match[1]).success) return null;
  return { id: match[1], identifier: `email-proof:${digest(match[2] ?? "")}` };
}
/** Generic client-attested email ownership; no Mail/workspace data or bearer. */
export function createEmailProofs(database: Database) {
  async function client(clientId: string, adapter?: AuthProofAdapter) {
    const row = adapter
      ? await adapter.findOne<Client>({
          model: "oauthClient",
          where: [{ field: "clientId", value: clientId }],
        })
      : (
          await database.sql<Client[]>`
				SELECT client_id AS "clientId",client_secret AS "clientSecret",redirect_uris AS "redirectUris",
					disabled,metadata,token_endpoint_auth_method AS "tokenEndpointAuthMethod",
					require_pkce AS "requirePKCE",grant_types AS "grantTypes",response_types AS "responseTypes"
				FROM auth.ba_oauth_client WHERE client_id=${clientId}`
        )[0];
    if (
      !row ||
      row.disabled ||
      !delegation.safeParse(row.metadata).success ||
      row.tokenEndpointAuthMethod !== "client_secret_basic" ||
      !row.requirePKCE ||
      !row.grantTypes?.includes("authorization_code") ||
      !row.responseTypes?.includes("code")
    )
      return null;
    return row;
  }
  async function load(ticket: string, query: string, adapter?: AuthProofAdapter) {
    const parts = ticketParts(ticket);
    if (!parts) return null;
    const row = adapter
      ? await adapter.findOne<{ value: string }>({
          model: "verification",
          where: [
            { field: "id", value: parts.id },
            { field: "identifier", value: parts.identifier },
            { field: "expiresAt", operator: "gt", value: new Date() },
          ],
        })
      : (
          await database.sql`SELECT value FROM auth.ba_verification WHERE id=${parts.id}
				AND identifier=${parts.identifier} AND expires_at>now()`
        )[0];
    if (!row) return null;
    let value: unknown;
    try {
      value = JSON.parse(row.value);
    } catch {
      return null;
    }
    const parsed = request.safeParse(value);
    if (!parsed.success) return null;
    const proof = parsed.data,
      params = new URLSearchParams(query);
    if (
      coordinates.some((key) => params.getAll(key).length !== 1 || params.get(key) !== proof[key])
    )
      return null;
    const registered = await client(proof.client_id, adapter);
    if (!registered?.redirectUris?.includes(proof.redirect_uri)) return null;
    return proof;
  }
  async function accountState(email: string) {
    const [row] = await database.sql`SELECT enabled,email_verified,legacy_password_login
			FROM auth.ba_user WHERE email=${email}`;
    if (!row) return "new" as const;
    return row.enabled && !row.email_verified && !row.legacy_password_login
      ? ("unverified" as const)
      : ("existing" as const);
  }
  const claimable = async (email: string) => (await accountState(email)) === "unverified";

  return {
    load,
    accountState,
    claimable,
    async claim(
      ticket: string,
      query: string,
      email: string,
      name: string,
      passwordHash: string,
      matchesPrevious: (hash: string) => Promise<boolean>,
    ) {
      const proof = await load(ticket, query),
        parts = ticketParts(ticket);
      if (!proof || !parts || proof.email !== email.trim().toLowerCase())
        return "unavailable" as const;
      return database.sql.begin(async (tx) => {
        const [locked] = await tx`SELECT id FROM auth.ba_verification
					WHERE id=${parts.id} AND identifier=${parts.identifier}
					AND expires_at>now() AND value=${JSON.stringify(proof)} FOR UPDATE`;
        if (!locked) return "unavailable" as const;
        const [user] = await tx`SELECT id,email_verified,legacy_password_login,enabled
					FROM auth.ba_user WHERE email=${proof.email} FOR UPDATE`;
        if (!user || !user.enabled || user.email_verified || user.legacy_password_login)
          return "unavailable" as const;
        const previous = await tx`SELECT password FROM auth.ba_account
					WHERE user_id=${user.id} AND provider_id='credential'`;
        for (const account of previous)
          if (account.password && (await matchesPrevious(account.password)))
            return "password-reused" as const;
        // Proof belongs to the mailbox holder, not to earlier unverified credentials.
        await tx`DELETE FROM auth.ba_oauth_access_token WHERE user_id=${user.id}`;
        await tx`DELETE FROM auth.ba_oauth_refresh_token WHERE user_id=${user.id}`;
        await tx`DELETE FROM auth.ba_oauth_consent WHERE user_id=${user.id}`;
        await tx`DELETE FROM auth.ba_session WHERE user_id=${user.id}`;
        await tx`DELETE FROM auth.ba_account WHERE user_id=${user.id}`;
        await tx`DELETE FROM auth.ba_verification WHERE value=${user.id}`;
        await tx`INSERT INTO auth.ba_account(id,account_id,provider_id,user_id,password,created_at,updated_at)
					VALUES(${randomUUID()},${user.id},'credential',${user.id},${passwordHash},now(),now())`;
        await tx`UPDATE auth.ba_user SET name=${name},email_verified=true,updated_at=now() WHERE id=${user.id}`;
        await tx`DELETE FROM auth.ba_verification WHERE id=${parts.id} AND identifier=${parts.identifier}`;
        return "claimed" as const;
      });
    },

    async issue(header: string | undefined, value: unknown) {
      const parsed = request.safeParse(value);
      if (!header?.startsWith("Basic ") || !parsed.success) return null;
      const raw = Buffer.from(header.slice(6), "base64").toString("utf8");
      const colon = raw.indexOf(":");
      if (colon < 1 || raw.length > 512) return null;
      let id: string, secret: string;
      try {
        const decode = (part: string) => decodeURIComponent(part.replace(/\+/g, " "));
        id = decode(raw.slice(0, colon));
        secret = decode(raw.slice(colon + 1));
      } catch {
        return null;
      }
      const proof = {
        ...parsed.data,
        email: parsed.data.email.trim().toLowerCase(),
      };
      const registered = await client(id);
      if (
        !registered ||
        id !== proof.client_id ||
        !registered.clientSecret ||
        !same(digest(secret), registered.clientSecret) ||
        !registered.redirectUris?.includes(proof.redirect_uri)
      )
        return null;
      const idValue = randomUUID(),
        secretValue = randomBytes(32).toString("base64url");
      await database.sql`INSERT INTO auth.ba_verification(id,identifier,value,expires_at)
				VALUES(${idValue},${`email-proof:${digest(secretValue)}`},${JSON.stringify(proof)},
					now()+interval '5 minutes')`;
      return `${idValue}.${secretValue}`;
    },
    async consume(ticket: string, query: string, email: string, adapter?: AuthProofAdapter) {
      const proof = await load(ticket, query, adapter),
        parts = ticketParts(ticket);
      if (!proof || !parts || proof.email !== email.trim().toLowerCase()) return false;
      if (adapter)
        return Boolean(
          await adapter.consumeOne({
            model: "verification",
            where: [
              { field: "id", value: parts.id },
              { field: "identifier", value: parts.identifier },
              { field: "expiresAt", operator: "gt", value: new Date() },
              { field: "value", value: JSON.stringify(proof) },
            ],
          }),
        );
      const rows = await database.sql`
				DELETE FROM auth.ba_verification WHERE id=${parts.id} AND identifier=${parts.identifier}
					AND expires_at>now() AND value=${JSON.stringify(proof)}
				RETURNING id`;
      return rows.length === 1;
    },
  };
}
