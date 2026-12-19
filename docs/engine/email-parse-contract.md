# Email/parse preview design

Selected follow-up to [cross-account copy](copy-contract.md) for
[issue5](https://github.com/krokhale/kurriermail-platform/issues/5). This document
records the engine/application-lead agreement before implementation. The bounded
implementation has author checks, independent engine review and actual SDK/S3
qualification at the revisions in the evidence artifact. This does not imply
full standard Mail or external-client qualification.

## Read operation

`Email/parse` interprets authorized blob bytes as an RFC5322/RFC6532 message
without importing an Email, assigning a Thread or changing durable state. It uses
the existing delegated actor and account Read grant. It creates no rows, object
copies, UIDs, change records or send jobs, and requires no Modify or Send-as.

Arguments are `accountId`, required `blobIds`, optional `properties`, optional
`bodyProperties`, and optional `fetchTextBodyValues`, `fetchHTMLBodyValues`,
`fetchAllBodyValues`, `maxBodyValueBytes`. Unknown arguments reject. Optional means
omitted: explicit null arrays, booleans or integers reject. The list accepts zero
to100 strings; repeated IDs count toward the input limit but are interpreted once.
Empty lists succeed. Noncanonical or unsupported opaque IDs are notFound items.

Supported explicit Email properties are id, blobId, threadId, mailboxIds, keywords,
size, receivedAt, subject, from, to, cc, bcc, replyTo, sender, messageId, inReplyTo,
references, sentAt, preview, hasAttachment, textBody, htmlBody, attachments,
bodyValues, bodyStructure and headers. `headers` is the ordered raw-header array
already used for MIME parts. Individual `header:Name:asForm` selectors remain
unsupported and reject the whole method with invalidArguments.

Omitted properties use the RFC8621 section4.9 list: messageId, inReplyTo,
references, sender, from, to, cc, bcc, replyTo, subject, sentAt, hasAttachment,
preview, bodyValues, textBody, htmlBody, attachments. An explicit empty array
returns empty parsed objects. Unlike Email/get, no id is forced into projections.
When selected, id/threadId/mailboxIds/keywords/receivedAt are null; blobId is the
requested input ID and size is the interpreted message byte length. Header fields
retain the existing preview parser semantics, including UTF-8/EAI and missing
header defaults. Thread lookup or reservation is not performed.

Body projection uses the existing ten default fields; headers and subParts require
explicit selection. Part IDs are local to the interpreted message, starting at1.
The existing conservative flat-body classification and opaque message/rfc822/global
leaves are retained. Inner messages are parsed only by another explicit call.
Known malformed transfer encodings reject the item, distinguishing valid empty
content. Unknown CTE keeps original octets and flags text encoding problems;
charset handling, LF body values, exact decoded downloads and UTF-8 truncation
match the MIME preview. The existing64KiB total body-value preview cap applies per
parsed message. maxBodyValueBytes0 adds no caller limit to that server cap; this
remains an explicitly bounded preview rather than a full Mail conformance claim.
maxBodyValueBytes accepts the JMAP UnsignedInt range0..9007199254740991; positive
values above65536 are valid but cannot increase the server preview cap. Negative,
fractional, null or out-of-range numbers reject with invalidArguments.

## Origins and nested part IDs

Accepted inputs are live account raw Email blobs (`e_`), actor-private unexpired
uploads (`u_`), existing Email part blobs (`p_`) and the derived IDs below. IDs
contain routing information, never authority. Shared Email readers may parse its
parts; an upload and all its descendants remain exclusive to the uploader even
when another principal has account Read. Upload expiry stays the existing one-hour
expiry: parsing or downloading never renews it. Identical hashes do not transfer
access between origins.

The published `p_<email UUID>_<numeric path>` scheme and resolver retain their
exact meaning. Parsing a raw e_ message emits those same p_ part IDs. New derived
parts use the versioned grammar:

```text
d1_e_<canonical Email UUID>_<path>_m_<path>[_m_<path>...]
d1_u_<canonical upload UUID>_<path>[_m_<path>...]
path := 1[_<canonical integer1..512>...]
```

Each path selects a nonmultipart leaf of the current message. `_m_` explicitly
reinterprets that leaf's decoded bytes as another message before applying the next
path. It is not implicit mailparse traversal through an opaque message attachment.
For example, parsing p_EMAIL_1_2 and selecting its inner part1.3 yields
d1_e_EMAIL_1_2_m_1_3. Parsing u_UPLOAD and selecting part1.2 yields
d1_u_UPLOAD_1_2. Parsing an existing derived leaf appends another `_m_` group.
Any authorized decoded leaf can be explicitly interpreted, independent of its
declared content type; this does not automatically execute or render its content.

IDs are at most255 ASCII bytes, with at most8 boundaries and31 numeric segments
across all groups. This counts message-boundary transitions in the global maximum
of30 edges; budgets never reset at a boundary. Each group starts with1, and
each root1 after a boundary consumes another numeric node/global edge. UUIDs and
integers use canonical spelling; missing, empty, repeated or trailing boundary
groups, zeroes, leading zeroes and alternate UUID forms reject as notFound.
d1_e requires at least one boundary; the zero-boundary Email form is p_. No part
table, derived payload publication, hash-only public handle or presigned URL is
introduced. If the parsed tree cannot generate bounded IDs for all its leaves,
the item is notParsable even when the projection omits its parts.

Authenticated downloads accept the new derived IDs through the existing URL.
They resolve the same origin and explicit boundaries, return only the selected
decoded octets, and preserve existing attachment/no-store/nosniff headers and
name/type validation. No charset conversion, remote fetch, range or streaming
support is added.
Derived-download failures retain the safe download codes notFound, invalidData,
tooLarge or unavailable (a server-side failure), without parser diagnostics.

## Authorization, work and failures

Resolve and authorize every origin before raw access. Release database locks for
object I/O/CPU, retain the shared owned capacity lease until uncancellable work
ends, and recheck current account Read plus the same live source/hash and upload
owner/expiry after all work before exposing results. Delete/expiry during work
moves that origin's IDs to notFound. Account or membership revocation aborts the
whole method under the existing safe method-error policy. Derived downloads apply
the same checks before and after their work. A raw-hash cache may share I/O inside
one call only after independently authorizing each origin and rechecking them all.

Per call, allow16MiB distinct authorized canonical source bytes and16MiB total
interpreted input-message bytes. Distinct logical inputs count separately toward
the latter even if they resolve to identical bytes. Cumulative MIME preflight and
decoded-byte work across inputs and nested stages is capped at64MiB. These are
independent budgets, never replenished at an attachment boundary. Existing limits
of512 parts, depth30 and64KiB/1024-line headers still apply to each MIME tree;
the header limit is per header block and every block's inspection counts toward
the shared64MiB work budget. Derived downloads use the same bounded resolver and
work budget for their single input. Global route limits additionally apply.
The hosted ingestion/cache, submission, MIME get/part download and explicit parse
preflight follow actual multipart allocations and keep attached messages opaque.
Inner headers are checked only after decoding an explicit parse boundary. This
also corrects a false oversized-header rejection of large base64 RFC822 attachments:
valid imports and their canonical p_ downloads agree. Previously successful p_
bytes/paths remain identical. Native IMAP section parsing keeps its separate
recursive message guards; this does not claim native PostgreSQL protocol parity.
Process sources sequentially with bounded
retained bytes; no unbounded task fan-out or new worker queue.

A successful response is:

```json
{"accountId":"ACCOUNT","parsed":{"BLOB":{}},"notParsable":null,"notFound":null}
```

The three groups are disjoint and cover every unique input. Empty groups are null;
failure lists follow first input order. notFound includes inaccessible, missing,
expired, deleted or invalid source/path IDs. notParsable covers readable sources
whose transfer decoding, message parsing or per-message identity/shape limits
fail. Object absence/integrity or infrastructure failure aborts with serverFail,
rather than misreporting valid source records as missing. Exceeding a cumulative
method budget aborts with tooLarge and no partial payload. Malformed arguments or
unsupported projections return invalidArguments. Existing safe account/grant and
authentication method errors remain unchanged. No raw parser diagnostics escape.

After qualification, advertise Email/parse and boolean `emailParse` only in the
existing vendor preview capability, with maxParseSourceBytes=16777216,
maxParseMessageBytes=16777216, maxParseWorkBytes=67108864,
maxParseMessageBoundaries=8 as numeric capability members outside features.
Standard Mail, external JMAP credentials and native PostgreSQL protocol parity
remain separately tracked.

## Acceptance before fixture upgrade

- Raw Email, private upload, existing p_ attachment and nested d1_ inputs; exact
  raw/decoded bytes, local part IDs and stable downloadable descendant IDs.
- Nested RFC822/global, base64/QP, UTF-8 headers and names, valid empty bytes,
  unknown/broken CTE/charset, LF values versus CRLF download and projections.
- Complete mixed result partitions, duplicate/empty inputs, invalid arguments,
  header/default/null shapes, all ID grammar and cumulative-budget boundaries.
- Same-hash origins do not bypass uploader privacy; wrong account, shared user,
  expiry, deletion, grant/member revocation, hash changes during gated I/O/CPU.
- Cancellation retains actual blocking capacity; no rows, states, thread keys,
  object publications or grants change; restart preserves derived byte identity.
- Independent exact-head engine review and actual SDK/S3 no-send journey in new
  disposable resources before a separately coordinated21995 fixture upgrade.
  Preserve existing provider jobs, canonical hashes, MIME previews and frontends.

Sources: [RFC8621 Email/parse](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.9),
[existing MIME preview](mime-parts-contract.md),
[remaining conformance inventory](jmap-completeness.md).
