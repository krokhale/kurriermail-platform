# MIME structure and attachment preview

Implemented bounded slice for [issue5](https://github.com/krokhale/kurriermail-platform/issues/5),
stacked after the reviewed SES development checkpoint. No full standard Mail
capability or native PostgreSQL IMAP parity is implied.

## Read contract

`Email/get` accepts `bodyStructure` in `properties` and a validated `bodyProperties`
array selecting `partId`, `blobId`, `size`, `headers`, `name`, `type`, `charset`,
`disposition`, `cid`, `language`, `location` and `subParts`. Unknown fields reject
with invalidArguments. Omitted/null bodyProperties uses the RFC default ten fields,
which exclude headers/subParts. Request subParts explicitly for a recursive tree.
Email/get's default Email properties still exclude bodyStructure. Projection applies
consistently regardless of property order. Individual header-form selectors remain
outside this slice.

Multipart nodes have null partId/blobId, zero size and child subParts; nonmultipart
nodes have stable part IDs and decoded size, with subParts null. message/rfc822 and
message/global are opaque leaves: downloading returns the embedded message bytes,
not recursively exposed inner parts. Preserve existing preview numbering: single
root1 and multipart children1.1,1.2,etc. These IDs are scoped to immutable Email IDs
and are not claims about IMAP section numbering.

Part fields include MIME essence type, decoded filename (disposition filename before
Content-Type name), text charset/default us-ascii or null for nontext, disposition,
CID without brackets/CFWS, language tags, Content-Location and optionally ordered
raw headers. URI/CID metadata is never fetched. The existing conservative flat
text/html/attachment classification remains a preview quality choice; this is not
full RFC recommended decomposition. fetchAllBodyValues includes text attachments;
body values retain the documented64KiB (65,536 bytes) total UTF-8 preview budget and truncation
flags. Body values normalize CRLF to LF after charset decoding; part downloads
preserve decoded octets and original line endings. Unknown encodings/charsets and
malformed text set isEncodingProblem. maxBodyValueBytes0 means no extra caller limit, not an empty value; the server
preview cap still applies. HTML is not rendered/executed by the engine.

MIME views are derived on demand from canonical raw bytes, including older Emails.
No new part table, attachment payload copies, mailbox IDs, source bytes or grants.
Metadata-only listing remains a database read when explicit summary properties
exclude bodyStructure/textBody/htmlBody/attachments/bodyValues. Implicit RFC default
Email properties include MIME lists and therefore may read raw bytes: the SDK
mailbox/conversation listing must use a separate typed metadata-only projection,
rather than silently fill absent body fields or rely on legacy cached MIME. At most100 IDs and16MiB aggregate
raw inspection per get call; larger MIME batches return preview tooLarge and can
be split. Existing parser depth30/parts512/header/work limits remain. Object I/O,
CPU and responses retain explicit bounded preview limits; no streaming claim.

## Download contract

Leaf blob IDs use `p_<email UUID>_<numeric path with underscores>`; e.g. the scoped
part1.2 is encoded in an opaque ID ending `_1_2`. Canonical segment validation rejects
zeroes, leading zeroes, malformed/overdeep paths and multipart targets. IDs contain
no secret or authority. `e_` raw message and `u_` uploader-only unreferenced blob IDs
keep their existing behavior.

Use the existing authenticated Session downloadUrl template. Part bytes are decoded
only for known Content-Transfer-Encoding, with no charset conversion. Unknown
encoding returns original body octets; malformed known encoding rejects with a
safe finite invalidData error rather than silently returning empty bytes. Quoted-printable
uses the established decoder in Strict mode, plus a truncated-final-escape guard;
invalid hex, lowercase hex, invalid CRLF/bytes and excessive encoded line lengths
reject rather than return the library's robust approximation. Valid empty data
and CRLF soft line breaks remain distinct. This is an explicit preview strictness
choice; raw MIME downloads remain available to authorized readers. Bytes
are rederived deterministically; raw source and Sent bytes are untouched.

Each request validates current Read permission and the live Email/account/hash
association before I/O, releases database locks during remote access/decoding and
rechecks the same association/current grant before response. Deleted Emails,
missing parts, wrong accounts or revoked access cannot use a stale part ID. Shared
users with current Read may download referenced parts; unreferenced uploads remain
uploader-only. Cancellation retains the shared capacity lease until uncancellable
parse/decode work actually ends.

The name/type URL variables select response metadata after bounded validation.
Content-Disposition is attachment with an ASCII fallback and RFC5987 UTF-8 filename;
Content-Type is a validated MIME essence, defaulting to the derived part type when
omitted. No-store and nosniff remain. No inline execution, remote resource fetch,
range support, public presigned URL or new permission path is added.

The preview capability advertises boolean mimeStructure/attachmentDownload features
and numeric maxMimeBytesPerGet on the capability object, outside its boolean features map.
Acceptance covers mixed/alternative/related MIME, encoded binary and Unicode names,
CID/language/location, opaque attached messages, unknown/broken encodings, empty
parts, size/path/projection boundaries, byte integrity/restart, wrong-account and
shared-user access, revocation/deletion during gated reads, cancellation ownership,
and actual SDK/browser download qualification against a separately checked fixture.

References: [RFC8621 body parts/get](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.1.4),
[RFC8620 downloads](https://www.rfc-editor.org/rfc/rfc8620.html#section-6.2),
[aerc subParts interoperability case](https://git.jordan.im/aerc/commit/985ce7a92be45fb4998675f47be469fa3472f96f.html).

The p_ scheme fixes the current bounded path/decoding interpretation. Future
parser changes must preserve existing blob-ID bytes or introduce a new versioned
ID scheme while retaining the old resolver. Duplicate requested Email IDs are
returned once, avoiding repeated large projections outside the raw inspection budget.
