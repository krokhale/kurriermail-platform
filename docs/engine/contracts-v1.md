# Hosted engine contract v1

Agreed foundation between engine and application leads, 18 December 2026. This is the contract target. An endpoint is implemented only when the capability/evidence record says so. Hosted metadata is PostgreSQL; imported SQLite/native evidence is separate.

## Resources and permissions

One configured application namespace (`kurriermail` initially) owns tenant mappings. Tenant, principal and account external keys are stable product-generated identifiers, not addresses. Engine IDs are opaque UUID strings. Principals map immutable `(authIssuer, authSubject)` pairs; email changes never reassign an identity. An active tenant membership is required in addition to every account grant. Accounts belong to tenants and outlive individual user assignments. Each active address routes into exactly one account; multiple aliases may share an account. Workspace administrative roles are not content grants.

Account grants contain `read`, `modify` and an explicit `sendAsAddressIds` array. Modify requires Read. Each allowed sending address must be active and belong to the same account/tenant. Grants are replaced atomically; empty rights revoke. Account contents, flags, server Drafts and Sent are shared across authorized users. The acting principal is separately recorded in durable audit records. Product billing/membership policy lives in TypeScript; the engine enforces its current configured memberships/grants, not a billing-service request on every protocol command.

## Authentication

The application verifies its existing Auth session, then signs a short-lived server assertion. Browser cookies, passwords and Auth ID tokens are not accepted as engine bearer credentials. All configured public keys use Ed25519 (`alg: EdDSA`) with an exact trusted issuer, fixed application namespace and allowed token kind. Key configuration is private host configuration; only public verification material is needed by the engine. No request-supplied JWKS URL, `jku`, `x5u` or algorithm negotiation is allowed.

Header: `alg=EdDSA`, a configured `kid`, and a token-kind-specific `typ`. Claims require `iss`, `aud`, `sub`, `purpose`, UUID `jti`, integer `iat` and `exp`; maximum lifetime is 60 seconds with at most 5 seconds clock skew. Assertions may be used for multiple requests within their lifetime; `jti` is not a consumed one-shot idempotency key.

| Kind | typ | aud | purpose | Subject/context |
| --- | --- | --- | --- | --- |
| Management | `kurriermail-engine-management+jwt` | `urn:kurriermail:engine:management` | `management` | `sub=kurriermail-web`; application/scopes come from trusted key config |
| Delegated user | `kurriermail-engine-delegation+jwt` | `urn:kurriermail:engine:data` | `user` | `sub=Auth subject`, `actorIssuer=Auth issuer`, `tenantId=engine tenant UUID` |

Recommended issuer: `urn:kurriermail:web`. Use distinct key IDs for management/delegation; key configuration limits each key to one kind. Key material does not confer both capabilities implicitly. A management key does not authorize JMAP, content downloads or content read. A user assertion does not authorize management. Every data request rechecks active tenant/principal/membership and current account grants. No grant list in the JWT is authoritative.

Start with an owner-only static JWKS configuration file and service restart for rotation; distribute new public keys before changing the signer. Retain old verification keys only for the 60-second lifetime plus skew, then remove deliberately. No remote key fetch in request processing. Product logout stops assertion minting; already minted assertions can begin new requests for at most 65 seconds. In-flight requests may finish afterward; that is not a wall-clock completion guarantee. Global Auth session termination needs an explicit disable/revocation notification if a shorter bound is required. Engine membership/grant/credential revocation is enforced independently of assertion expiry. Previously returned bytes/client caches cannot be recalled.

All HTTP uses TLS except an explicitly selected loopback development test origin; this does not authorize public cleartext listeners. Public URLs come from configured trusted origin rather than request Host/forwarded headers.

## Management API

JSON uses camelCase. All paths are application-scoped by the validated management key, never a request-selected application. Path external keys are URL path segments, maximum 128 characters, restricted to ASCII letters/digits/underscore/hyphen/dot. IDs are engine UUIDs.

| Method/path | Request | Resource |
| --- | --- | --- |
| PUT `/v1/tenants/{externalKey}` | `{ active, displayName }` | Tenant |
| PUT `/v1/principals/{externalKey}` | `{ authIssuer, authSubject, active }` | Principal |
| PUT `/v1/tenants/{tenantId}/members/{principalId}` | `{ active }` | Tenant member |
| PUT `/v1/tenants/{tenantId}/accounts/{externalKey}` | `{ displayName, active }` | Account |
| PUT `/v1/tenants/{tenantId}/addresses/{externalKey}` | `{ accountId, email, active }` | Address |
| PUT `/v1/tenants/{tenantId}/accounts/{accountId}/grants/{principalId}` | `{ read, modify, sendAsAddressIds }` | Grant |
| PUT `/v1/tenants/{tenantId}/credentials/{externalKey}` | `{ principalId, label, protocols, secret }` | Credential metadata |
| POST `/v1/tenants/{tenantId}/credentials/{credentialId}/revoke` | `{}` | Credential metadata |
| GET `/v1/operations/{operationId}` | none | Operation |

Resource GETs use the same resource paths as PUT and return `{ resource }`. List GETs are `/v1/tenants`, `/v1/principals`, `/v1/tenants/{tenantId}/members`, `/accounts`, `/addresses`, `/credentials` (the latter three under the same tenant prefix), and `/v1/tenants/{tenantId}/accounts/{accountId}/grants`. Lists return `{ list, nextCursor }`, with default `limit=50`, maximum 100, UUID keyset ordering and optional opaque `cursor` from the previous response. `nextCursor` is null at the end. Invalid limit/cursor is rejected; a cursor is never authorization. Grants/members have `id=principalId` for ordering. Concurrent list pagination is a current-state scan, not an incremental sync/snapshot contract. Domain readiness/provider operations are deliberately a later contract: there is no synthetic successful DNS/SES provisioning endpoint. No raw content is accessible through management.

All writes require an `Idempotency-Key`, recommended UUID, maximum 128 visible ASCII characters. Operation uniqueness is `(application, key)`. Canonical method/path/typed-body intent is SHA-256 fingerprinted; secrets are never stored in plaintext or in the operation response. Identical replay returns the original committed result/operation ID; different intent with the same key returns 409 `idempotencyConflict`. Completed operation and resource writes commit in the same transaction; concurrent retries serialize. Failed mutations produce no completed operation. The client can retry the exact request after transport uncertainty.

Successful local operations return HTTP 200 with `{ operationId, resource }`. `resource` contains its `id` and relevant typed fields; account creation initializes INBOX/Drafts/Sent/Trash/Junk in the same transaction. Operation reads return `{ id, status: "succeeded", result: { resource } }`. There are no fabricated `queued` provider operations; later asynchronous work will have separately implemented durable states.

Updates require matching immutable mapping fields: a principal external key cannot be rebound to a different Auth issuer/subject, and an address external key cannot be silently moved to another account. Mutable fields may change with a new idempotency key. Idempotency prevents repeating one operation; it is not optimistic concurrency control between unrelated intents. Permission replacement applies the caller's complete desired grant; caller serialization is required until a version precondition is added.

Errors: `{ error: { code, message } }`, messages are fixed safe English diagnostics for server SDK classification, not localized UI copy. HTTP 400 `invalidRequest`, 401 `unauthenticated`, 403 `forbidden`, 404 `notFound`, 409 `conflict` or `idempotencyConflict`, 413 `tooLarge`, 503 `unavailable`. Tenant/resource mismatches return notFound without revealing foreign resources. Unknown fields and malformed IDs are rejected.

## External-client credentials

The server-side SDK generates a 32-random-byte base64url `secret`; the engine stores an Argon2id hash only and returns metadata. The SDK displays the secret once after successful commit and never persists/logs it. It retains it only as needed for the same HTTP retry. A lost browser response requires creating/revoking a replacement, not retrieving the old plaintext. Idempotency replays return metadata only. Credential purpose is per user/device/workspace; active grants determine accessible accounts. Credential creation is immutable per external key; different creation intent requires a new external key. Repeating a creation after revocation never reactivates it. Revocation is permanent for that credential.

`protocols` is a nonempty distinct subset of `imap`, `smtp`, `dav`. The proposed mail connection login is `c_{credentialId}.a_{accountId}`; DAV login is `c_{credentialId}` and discovers current granted collections. Each connection login is bound to the credential's principal/tenant. The email address/From is not an authentication identity. Grant removal does not rotate other credentials; credential revocation does not remove accounts or peers' grants. Native proof is required when PG protocol adapters are ported.

## JMAP discovery and incremental implementation

Delegated bearer is required for GET `/.well-known/jmap`, GET `/jmap/session`, POST `/jmap`, and eventual upload/download/event endpoints. The discovery URL returns the Session JSON directly. Session fields follow RFC 8620: `capabilities`, `accounts`, `primaryAccounts`, `username`, `apiUrl`, `downloadUrl`, `uploadUrl`, `eventSourceUrl`, `state`. Username identifies the actor; account keys are engine account IDs. Account `name`, `isPersonal`, `isReadOnly`, `accountCapabilities` reflect current grants. All first-release accounts are tenant-owned (`isPersonal=false`); readonly means no mailbox mutation, separately from send-as grants.

The first foundation advertises `urn:ietf:params:jmap:core` and custom `urn:kurriermail:params:jmap:mail-preview`. It does NOT advertise full `urn:ietf:params:jmap:mail` or submission before their mandatory behavior is implemented and tested. Preview-supported standard-named methods use the preview capability in `using`; SDK discovers capabilities and fails explicitly for absent features. Unknown methods/capabilities return JMAP errors, not fabricated empty success. `Core/echo` is standard core. The Session's preview capability lists `supportedMethods` and `features`; unsupported upload/submission/events remain absent features and return explicit errors if called. JMAP URL templates remain protocol-defined, including query parameters.

Logical Email IDs are distinct from blob hashes, RFC Message-ID and folder membership IDs. A MOVE keeps Email ID but allocates the destination IMAP UID transactionally. Separately accepted identical deliveries/imports may coexist as separate Email objects. Original message bytes stay immutable; edited draft content creates a new Email version/object rather than rewriting the referenced raw blob. Cross-account copying creates a separate destination logical object. COPY/multiple-membership and flag mapping must be explicitly tested across IMAP/JMAP rather than deduplicated by bytes.

Changes/tombstones commit with each mutation. Account-scoped opaque state strings identify durable committed change order, not wall clock or uncommitted PostgreSQL sequence allocation. Reconnect fetches changes; expired cursors require full resynchronization. SSE is only a wakeup/changed-state mechanism. A revoked account/member terminates relevant streams and denies new commands; already buffered responses cannot be recalled. No calendar/contact web capability is implied by JMAP Mail; DAV collection grants remain separate resources.

## First real acceptance slice

Two principals, one tenant-owned shared account, separate credentials, exact bytes and shared flags; unauthorized third principal and foreign tenant denied. Management retry/concurrent replay and key/body conflicts; wrong token kind/audience/issuer/kid/expiry denied. Remove one grant while its stream/client remains connected, then verify that user loses access and peer/current account data remain intact. Restart preserves IDs/change/revocation state. Current foundation claims only methods actually exercised against disposable PostgreSQL and the real HTTP boundary. SES sending, receiving and DNS readiness must be independently exercised when the provider is added.

## Subsequent tested mail preview

The [mail-preview contract](mail-preview.md) describes the implemented read/import/download, shared mutation and durable-change subset. The original Session/Core-only milestone remains separately fingerprinted in its evidence receipt. Discover current supportedMethods/features instead of inferring capabilities from historical milestones.
