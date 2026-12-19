import { type KeyObject, randomBytes, randomUUID } from "node:crypto";
import { SignJWT } from "jose";
import { z } from "zod";
import { requestCapabilities } from "./capabilities";
import { createCopyClient } from "./copy";
import { createDavClient, type RequestOptions } from "./dav";
import { readStateChanges } from "./events";
import { createHeaderClient } from "./headers";
import { createMailClient } from "./mail";
import { createMailboxClient } from "./mailboxes";
import { createMessageMutationClient } from "./messages";
import { protocolId } from "./method";
import { downloadMetadata, partBlobId } from "./mime";
import { createParseClient } from "./parse";
import { createReplyContextClient } from "./reply-context";
import { createSubmissionClient } from "./submission";
import {
  type Actor,
  type CallOptions,
  type Grant,
  JMAP_MAIL,
  JMAP_PREVIEW,
  type JmapResponse,
  type JmapSession,
  type MethodCall,
  type PageOptions,
  type Protocol,
} from "./types";

export type { CopyCleanup, CopyInput, CopyOutcome, CopyResponse } from "./copy";
export type { CalendarEvent, Collection, CollectionKind, Contact, DavObject } from "./dav";
export type {
  HeaderField,
  HeaderForm,
  HeaderOptions,
  HeaderProjection,
  HeaderSelector,
  MessageHeaders,
  ParsedHeaders,
} from "./headers";
export type { EmailImport, ImportMessagesInput, ImportMessagesResult } from "./imports";
export type {
  Email,
  EmailBodyPart,
  EmailSummary,
  Mailbox,
  MailboxChanges,
  MailChanges,
  MessageFilter,
  MessagePatch,
  MessageQuery,
  PreparedReply,
  Thread,
} from "./mail";
export type {
  MailboxFilter,
  MailboxListPage,
  MailboxPageQuery,
  MailboxQuery,
  MailboxQueryResult,
  MailboxSetInput,
  MailboxSetResult,
} from "./mailboxes";
export type { MessageSetInput, MessageSetResult } from "./messages";
export type { ParsedEmail, ParsedMessages, ParseOptions } from "./parse";
export type { DraftReplyContextResult, ReplyContext } from "./reply-context";
export type {
  DraftInput,
  Identity,
  IdentityDetails,
  IdentityGetResult,
  ReplyHeaders,
  Submission,
  SubmissionGetResult,
} from "./submission";
export * from "./types";

const uuid = z.uuid();
const createdIdsSchema = z.record(protocolId, protocolId);
const externalKey = z
  .string()
  .min(1)
  .max(128)
  .regex(/^[A-Za-z0-9_.-]+$/);
const resourceSchema = z.object({ id: uuid }).catchall(z.unknown());
const mutationSchema = z.object({ operationId: uuid, resource: resourceSchema });
const resourcePageSchema = z.object({
  list: z.array(resourceSchema),
  nextCursor: z.string().nullable(),
});
const accountSchema = z.object({
  name: z.string(),
  isPersonal: z.boolean(),
  isReadOnly: z.boolean(),
  accountCapabilities: z.record(z.string(), z.unknown()),
});
const sessionSchema = z.object({
  capabilities: z.record(z.string(), z.unknown()),
  accounts: z.record(z.string(), accountSchema),
  primaryAccounts: z.record(z.string(), z.string()),
  username: z.string(),
  apiUrl: z.url(),
  downloadUrl: z.string(),
  uploadUrl: z.string(),
  eventSourceUrl: z.string(),
  state: z.string(),
});
const grantSchema = z
  .object({ read: z.boolean(), modify: z.boolean(), sendAsAddressIds: z.array(uuid).max(100) })
  .strict()
  .refine((grant) => !grant.modify || grant.read, "Modify requires Read");

export class EngineError extends Error {
  constructor(
    readonly code: string,
    readonly status = 0,
  ) {
    super(`Engine operation failed: ${code}`);
    this.name = "EngineError";
  }
  get retryable() {
    return this.status === 0 || this.status === 503;
  }
}
export type SigningKey = { kid: string; key: CryptoKey | KeyObject };
export type EngineConfig = {
  baseUrl: string;
  issuer?: string;
  management: SigningKey;
  delegation: SigningKey;
  allowLoopbackHttp?: boolean;
  fetch?: typeof fetch;
  timeoutMs?: number;
};

// This package has no browser export. It accepts trusted server context; it does
// not verify a product session or turn a submitted user ID into an authenticated actor.
export function createEngineClient(config: EngineConfig) {
  const origin = new URL(config.baseUrl);
  const loopback = ["localhost", "127.0.0.1", "[::1]"].includes(origin.hostname);
  if (
    origin.username ||
    origin.password ||
    origin.search ||
    origin.hash ||
    origin.pathname !== "/" ||
    (origin.protocol !== "https:" &&
      !(config.allowLoopbackHttp && loopback && origin.protocol === "http:"))
  ) {
    throw new EngineError("invalidConfiguration");
  }
  if (
    !config.management.kid ||
    !config.delegation.kid ||
    config.management.kid === config.delegation.kid
  )
    throw new EngineError("invalidConfiguration");
  const issuer = config.issuer ?? "urn:kurriermail:web";
  const transport = config.fetch ?? fetch;
  const timeoutMs = config.timeoutMs ?? 15_000;

  async function token(actor?: Actor) {
    const kind = actor ? "delegation" : "management";
    const selected = config[kind];
    const now = Math.floor(Date.now() / 1000);
    if (actor) uuid.parse(actor.tenantId);
    return new SignJWT(
      actor
        ? { purpose: "user", actorIssuer: actor.authIssuer, tenantId: actor.tenantId }
        : { purpose: "management" },
    )
      .setProtectedHeader({
        alg: "EdDSA",
        kid: selected.kid,
        typ: `kurriermail-engine-${kind}+jwt`,
      })
      .setIssuer(issuer)
      .setAudience(`urn:kurriermail:engine:${actor ? "data" : "management"}`)
      .setSubject(actor ? actor.authSubject : "kurriermail-web")
      .setJti(randomUUID())
      .setIssuedAt(now)
      .setExpirationTime(now + 60)
      .sign(selected.key);
  }
  async function request(path: string, options: RequestOptions = {}): Promise<unknown> {
    const destination = new URL(path, origin);
    if (destination.origin !== origin.origin || destination.username || destination.password)
      throw new EngineError("invalidDestination");
    const method = options.method ?? "GET";
    if (method !== "GET" && !options.actor)
      z.string()
        .min(1)
        .max(128)
        .regex(/^[\x21-\x7e]+$/)
        .parse(options.key);
    let response: Response;
    try {
      response = await transport(destination, {
        method,
        redirect: "error",
        cache: "no-store",
        signal: AbortSignal.timeout(timeoutMs),
        headers: {
          Authorization: `Bearer ${await token(options.actor)}`,
          Accept: "application/json",
          ...(options.body === undefined ? {} : { "Content-Type": "application/json" }),
          ...(options.key ? { "Idempotency-Key": options.key } : {}),
          ...(options.condition && "create" in options.condition ? { "If-None-Match": "*" } : {}),
          ...(options.condition && "match" in options.condition
            ? {
                "If-Match": z
                  .string()
                  .min(2)
                  .max(256)
                  .regex(/^"[^"\r\n]+"$/)
                  .parse(options.condition.match),
              }
            : {}),
        },
        ...(options.body === undefined ? {} : { body: JSON.stringify(options.body) }),
      });
    } catch {
      throw new EngineError("unavailable");
    }
    // Bound diagnostic/API JSON; large MIME bodies use their separate streaming contract.
    let body: unknown;
    try {
      const reader = response.body?.getReader();
      const chunks: Uint8Array[] = [];
      let size = 0;
      if (!reader) throw new Error();
      while (true) {
        const part = await reader.read();
        if (part.done) break;
        size += part.value.length;
        if (size > 4 * 1024 * 1024) {
          await reader.cancel();
          throw new Error();
        }
        chunks.push(part.value);
      }
      body = JSON.parse(Buffer.concat(chunks).toString("utf8"));
    } catch {
      throw new EngineError("invalidResponse", response.status);
    }
    if (!response.ok) {
      const error = z
        .object({
          error: z.object({
            code: z.enum([
              "invalidRequest",
              "unauthenticated",
              "forbidden",
              "notFound",
              "conflict",
              "idempotencyConflict",
              "tooLarge",
              "unavailable",
              "invalidData",
              "preconditionFailed",
              "unsupportedEdit",
              "rateLimited",
              "tooManyOccurrences",
            ]),
          }),
        })
        .safeParse(body);
      throw new EngineError(
        error.success ? error.data.error.code : "invalidResponse",
        response.status,
      );
    }
    return body;
  }
  const segment = (value: string) => encodeURIComponent(externalKey.parse(value));
  const tenantPath = (id: string) => `/v1/tenants/${uuid.parse(id)}`;
  async function mutate(path: string, body: unknown, key: string, method: "PUT" | "POST" = "PUT") {
    return mutationSchema.parse(await request(path, { method, body, key }));
  }
  async function list(path: string, options: PageOptions = {}) {
    const url = new URL(path, origin);
    if (options.limit !== undefined)
      url.searchParams.set("limit", String(z.number().int().min(1).max(100).parse(options.limit)));
    if (options.cursor !== undefined)
      url.searchParams.set("cursor", z.string().min(1).max(2048).parse(options.cursor));
    return resourcePageSchema.parse(await request(url.href));
  }
  const management = {
    tenants: {
      upsert: (key: string, input: { active: boolean; displayName: string }, operation: string) =>
        mutate(
          `/v1/tenants/${segment(key)}`,
          z
            .object({ active: z.boolean(), displayName: z.string().trim().min(1).max(200) })
            .strict()
            .parse(input),
          operation,
        ),
      list: (options?: PageOptions) => list("/v1/tenants", options),
      get: async (key: string) =>
        z.object({ resource: resourceSchema }).parse(await request(`/v1/tenants/${segment(key)}`))
          .resource,
    },
    principals: {
      upsert: (
        key: string,
        input: { authIssuer: string; authSubject: string; active: boolean },
        operation: string,
      ) =>
        mutate(
          `/v1/principals/${segment(key)}`,
          z
            .object({
              authIssuer: z.string().min(1).max(2048),
              authSubject: z.string().min(1).max(512),
              active: z.boolean(),
            })
            .strict()
            .parse(input),
          operation,
        ),
      list: (options?: PageOptions) => list("/v1/principals", options),
    },
    members: {
      set: (tenant: string, principal: string, active: boolean, operation: string) =>
        mutate(`${tenantPath(tenant)}/members/${uuid.parse(principal)}`, { active }, operation),
      list: (tenant: string, options?: PageOptions) =>
        list(`${tenantPath(tenant)}/members`, options),
    },
    accounts: {
      upsert: (
        tenant: string,
        key: string,
        input: { displayName: string; active: boolean },
        operation: string,
      ) => mutate(`${tenantPath(tenant)}/accounts/${segment(key)}`, input, operation),
      list: (tenant: string, options?: PageOptions) =>
        list(`${tenantPath(tenant)}/accounts`, options),
    },
    addresses: {
      upsert: (
        tenant: string,
        key: string,
        input: { accountId: string; email: string; active: boolean },
        operation: string,
      ) =>
        mutate(
          `${tenantPath(tenant)}/addresses/${segment(key)}`,
          z
            .object({ accountId: uuid, email: z.email(), active: z.boolean() })
            .strict()
            .parse(input),
          operation,
        ),
      list: (tenant: string, options?: PageOptions) =>
        list(`${tenantPath(tenant)}/addresses`, options),
    },
    access: {
      replace: (
        tenant: string,
        account: string,
        principal: string,
        grant: Grant,
        operation: string,
      ) =>
        mutate(
          `${tenantPath(tenant)}/accounts/${uuid.parse(account)}/grants/${uuid.parse(principal)}`,
          grantSchema.parse(grant),
          operation,
        ),
      list: (tenant: string, account: string, options?: PageOptions) =>
        list(`${tenantPath(tenant)}/accounts/${uuid.parse(account)}/grants`, options),
    },
    credentials: {
      // A prepared credential stays in memory for uncertain HTTP retries. Callers
      // must never put it in a durable product operation or log it.
      prepare: () => ({
        externalKey: randomUUID(),
        secret: randomBytes(32).toString("base64url"),
        operationId: randomUUID(),
      }),
      create: (
        tenant: string,
        key: string,
        input: { principalId: string; label: string; protocols: Protocol[]; secret: string },
        operation: string,
      ) =>
        mutate(
          `${tenantPath(tenant)}/credentials/${segment(key)}`,
          z
            .object({
              principalId: uuid,
              label: z.string().trim().min(1).max(200),
              protocols: z
                .array(z.enum(["imap", "smtp", "dav"]))
                .min(1)
                .max(3),
              secret: z.string().regex(/^[A-Za-z0-9_-]{43}$/),
            })
            .strict()
            .parse(input),
          operation,
        ),
      revoke: (tenant: string, id: string, operation: string) =>
        mutate(`${tenantPath(tenant)}/credentials/${uuid.parse(id)}/revoke`, {}, operation, "POST"),
      list: (tenant: string, options?: PageOptions) =>
        list(`${tenantPath(tenant)}/credentials`, options),
    },
    collections: {
      list: (tenant: string, options?: PageOptions) =>
        list(`${tenantPath(tenant)}/collections`, options),
      access: {
        list: (tenant: string, collection: string, options?: PageOptions) =>
          list(`${tenantPath(tenant)}/collections/${uuid.parse(collection)}/grants`, options),
        replace: (
          tenant: string,
          collection: string,
          principal: string,
          grant: { read: boolean; modify: boolean },
          operation: string,
        ) =>
          mutate(
            `${tenantPath(tenant)}/collections/${uuid.parse(collection)}/grants/${uuid.parse(principal)}`,
            z
              .object({ read: z.boolean(), modify: z.boolean() })
              .strict()
              .refine((v) => !v.modify || v.read)
              .parse(grant),
            operation,
          ),
      },
    },
    operations: { get: (id: string) => request(`/v1/operations/${uuid.parse(id)}`) },
  };
  async function session(actor: Actor): Promise<JmapSession> {
    const result = sessionSchema.parse(await request("/jmap/session", { actor }));
    // The SDK never forwards a signed assertion to an endpoint selected by a response.
    if (new URL(result.apiUrl).origin !== origin.origin)
      throw new EngineError("invalidDestination");
    return result;
  }
  async function call(
    actor: Actor,
    current: JmapSession,
    calls: MethodCall[],
    options: CallOptions = {},
  ): Promise<JmapResponse> {
    const parsedOptions = z
      .object({
        createdIds: createdIdsSchema.refine((map) => Object.keys(map).length <= 1600).optional(),
      })
      .strict()
      .parse(options);
    const using = requestCapabilities(
      current,
      calls,
      () => new EngineError("unsupportedCapability"),
    );
    const body = await request(current.apiUrl, {
      actor,
      method: "POST",
      body: { using, methodCalls: calls, ...parsedOptions },
    });
    const result = z
      .object({
        methodResponses: z.array(z.tuple([z.string(), z.record(z.string(), z.json()), z.string()])),
        sessionState: z.string(),
        createdIds: createdIdsSchema.optional(),
      })
      .safeParse(body);
    if (!result.success) throw new EngineError("invalidResponse");
    const parsed = result.data;
    if (
      parsedOptions.createdIds !== undefined &&
      (!parsed.createdIds ||
        Object.keys(parsedOptions.createdIds).some(
          (key) => !Object.hasOwn(parsed.createdIds!, key),
        ))
    )
      throw new EngineError("invalidResponse");
    return parsed;
  }
  function template(value: string, fields: Record<string, string>) {
    let url = value;
    for (const [name, field] of Object.entries(fields))
      url = url.replaceAll(`{${name}}`, encodeURIComponent(field));
    if (/[{}]/.test(url) || new URL(url, origin).origin !== origin.origin)
      throw new EngineError("invalidDestination");
    return new URL(url, origin).href;
  }
  function feature(current: JmapSession, name: string) {
    if (current.capabilities[JMAP_MAIL]) return;
    const capability = z
      .object({ features: z.record(z.string(), z.boolean()) })
      .safeParse(current.capabilities[JMAP_PREVIEW]);
    if (!capability.success || !capability.data.features[name])
      throw new EngineError("unsupportedCapability");
  }
  async function raw(
    actor: Actor,
    destination: string,
    body?: Uint8Array,
    contentType: "message/rfc822" | "application/octet-stream" = "message/rfc822",
  ) {
    const url = new URL(destination, origin);
    if (url.origin !== origin.origin || url.username || url.password)
      throw new EngineError("invalidDestination");
    let response: Response;
    try {
      response = await transport(url, {
        method: body ? "POST" : "GET",
        redirect: "error",
        cache: "no-store",
        signal: AbortSignal.timeout(timeoutMs),
        headers: {
          Authorization: `Bearer ${await token(actor)}`,
          ...(body ? { "Content-Type": contentType } : {}),
        },
        ...(body ? { body: Uint8Array.from(body).buffer } : {}),
      });
    } catch {
      throw new EngineError("unavailable");
    }
    if (!response.ok)
      throw new EngineError(
        response.status === 400
          ? "invalidData"
          : response.status === 413
            ? "tooLarge"
            : response.status === 403
              ? "forbidden"
              : response.status === 404
                ? "notFound"
                : "unavailable",
        response.status,
      );
    return response;
  }
  async function upload(
    actor: Actor,
    current: JmapSession,
    accountId: string,
    bytes: Uint8Array,
    contentType: "message/rfc822" | "application/octet-stream" = "message/rfc822",
  ) {
    feature(current, "upload");
    uuid.parse(accountId);
    const response = await raw(
      actor,
      template(current.uploadUrl, { accountId }),
      bytes,
      contentType,
    );
    return z
      .object({
        accountId: uuid,
        blobId: z.string(),
        type: z.string(),
        size: z.number().int().nonnegative(),
      })
      .parse(await response.json());
  }
  async function download(actor: Actor, current: JmapSession, accountId: string, blobId: string) {
    feature(current, "download");
    uuid.parse(accountId);
    return raw(
      actor,
      template(current.downloadUrl, {
        accountId,
        blobId,
        name: "message.eml",
        type: "message/rfc822",
      }),
    );
  }
  async function downloadPart(
    actor: Actor,
    current: JmapSession,
    accountId: string,
    blobId: string,
    metadata: { name: string; type: string },
  ) {
    feature(current, "attachmentDownload");
    uuid.parse(accountId);
    const part = partBlobId.parse(blobId);
    if (part.startsWith("d1_")) feature(current, "emailParse");
    const fields = downloadMetadata.parse(metadata);
    return raw(actor, template(current.downloadUrl, { accountId, blobId: part, ...fields }));
  }
  async function* subscribe(actor: Actor, current: JmapSession, signal: AbortSignal) {
    feature(current, "events");
    const destination = template(current.eventSourceUrl, {
      types:
        current.capabilities[JMAP_MAIL] ||
        z
          .object({ supportedMethods: z.array(z.string()) })
          .safeParse(current.capabilities[JMAP_PREVIEW])
          .data?.supportedMethods.includes("Thread/get")
          ? "Email,Mailbox,Thread"
          : "Email,Mailbox",
      closeafter: "no",
      ping: "30",
    });
    const controller = new AbortController();
    const abort = () => controller.abort();
    signal.addEventListener("abort", abort, { once: true });
    if (signal.aborted) abort();
    const deadline = setTimeout(abort, timeoutMs);
    try {
      const response = await transport(destination, {
        redirect: "error",
        cache: "no-store",
        signal: controller.signal,
        headers: { Authorization: `Bearer ${await token(actor)}`, Accept: "text/event-stream" },
      });
      clearTimeout(deadline); // Only headers have a timeout; streams outlive ordinary requests.
      if (
        !response.ok ||
        !response.body ||
        !response.headers.get("content-type")?.startsWith("text/event-stream")
      ) {
        await response.body?.cancel();
        throw new EngineError(
          response.status === 403 ? "forbidden" : "invalidResponse",
          response.status,
        );
      }
      yield* readStateChanges(response.body);
    } catch (error) {
      if (error instanceof EngineError) throw error;
      throw new EngineError("unavailable");
    } finally {
      clearTimeout(deadline);
      signal.removeEventListener("abort", abort);
      controller.abort();
    }
  }
  return {
    management,
    mail: {
      session,
      call,
      upload,
      download,
      downloadPart,
      subscribe,
      ...createMailClient(call, (code, status) => new EngineError(code, status)),
      ...createMailboxClient(call, (code, status) => new EngineError(code, status)),
      ...createMessageMutationClient(call, (code, status) => new EngineError(code, status)),
      ...createCopyClient(call, (code, status) => new EngineError(code, status)),
      ...createParseClient(call, (code, status) => new EngineError(code, status)),
      ...createHeaderClient(call, (code, status) => new EngineError(code, status)),
      ...createReplyContextClient(call, (code, status) => new EngineError(code, status)),
      ...createSubmissionClient(call, (code, status) => new EngineError(code, status)),
    },
    dav: createDavClient(request),
  };
}
export type EngineClient = ReturnType<typeof createEngineClient>;
