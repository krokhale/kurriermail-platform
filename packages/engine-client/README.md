# Engine SDK

`@kurrier/engine` is a server-only typed client for the management and delegated
JMAP contracts in [engine contract v1](../../docs/engine/contracts-v1.md) once
integrated. It owns HTTP/signing/schema adaptation, not product session validation
or mail persistence. Hosts must authenticate the actual user before supplying an actor.

Management and user delegation use separate Ed25519 keys, token kinds and audiences.
Assertions expire in 60 seconds; engine current grants remain authoritative. The SDK
refuses public HTTP, cross-origin Session API destinations and HTTP redirects.
Loopback HTTP requires an explicit test/development option. Private keys and client
credential secrets must never reach browsers except the intended one-time app-password
response to its authorized user.

Every management mutation takes an explicit stable idempotency key. No automatic
mutation retry is performed. A credential is prepared once in server memory before
sending and retained only for exact transport retries; never persist its plaintext
in an outbox. Lost browser response requires replacement/revocation.

JMAP calls discover standard or preview capabilities and refuse unsupported methods.
The preview advertises individual read/write/upload/download/event capabilities;
it does not imply complete standard JMAP Mail or Internet submission. UI must report missing features honestly. `mail.subscribe` uses authenticated fetch and a bounded SSE parser. Streams are
not automatically reconnected with stale actor context: the host re-verifies the
product session, discovers Session again and obtains a new assertion. Change hints
trigger canonical reconciliation, including after reconnect.

No mutable mail mirror
is introduced in product PostgreSQL.

`pnpm --filter @kurrier/engine check` and `test` cover signing separation, actor
binding, transport uncertainty, secret-free diagnostics and capability/destination
checks. These fixtures do not prove real engine or external-client interoperability;
record actual integration evidence separately.

The `dav` client follows the independent Contacts/Calendar preview contract: explicit
collections, JSON summaries over canonical RFC resources, exact conditional ETags,
partial typed PATCH, raw creation, durable collection changes and bounded calendar
windows. Read labels retain arbitrary imported TYPE strings; typed replacements
accept the initial known labels. Valid raw events without explicit DTEND have a
nullable read summary and remain view-only; typed writes require an explicit end.
No native DAV/scheduling or DAV push capability is inferred.

`mail.identities`, `mail.saveDraft`, `mail.submit` and `mail.submission` adapt the
[draft/internal submission contract](../../docs/engine/submission-preview-contract.md).
Retain the same caller-generated mutation UUID and exact payload, including initial
state, for an explicit uncertain retry. Draft replacement uses Email state; optional
submission preconditions use EmailSubmission state. The SDK never invents a retry.
HTTP200 with `notCreated` is a rejection, not acceptance. Accepted result replay
returns original metadata; `mail.submission` obtains current delivery status.

`mail.upload` defaults to `message/rfc822`; its optional final content type accepts
`application/octet-stream` for attachment bytes. Draft attachments supply their
media type and filename separately. Canonical MIME, jobs, shared Sent state and
recipient copies stay in the engine. No standard submission capability, provider
acceptance or external delivery is inferred from the internal preview.
