# Canonical header projection contract

Agreed next read-only slice for [issue5](https://github.com/krokhale/kurriermail-platform/issues/5),
after the qualified [Email/parse preview](email-parse-contract.md). Engine and
application leads agreed this syntax, limits and cache boundary before code.
Author checks, independent review and actual SDK/S3 qualification pass, recorded
in the [header evidence](evidence-headers-2026-12-19.json). That evidence retains
the compatibility defects found and corrected during review and integration.
All fixture upgrades preserved existing records; the final readback preserved
all seven prior SES jobs, canonical hashes and the original browser thread,
with zero new sends.

## Selected properties

Share one header selector validator/decoder between Email/get, Email/parse and
their EmailBodyPart projections. Accept:

```text
header:<name>[:as<form>][:all]
form = Raw | Text | Addresses | GroupedAddresses | MessageIds | Date | URLs
```

The literal prefix, suffix names, form names and suffix order are case-sensitive.
The name has1..255 printable ASCII bytes33..126 excluding colon. Match the source
field name case-insensitively, but preserve the exact requested JSON property key.
Raw is the default. :all may follow the name directly or follow :asForm; reject
unknown, repeated, empty, reordered or extra suffixes with invalidArguments.
All suffix/name validation occurs before source I/O, independent of whether that
header exists. There is no best-effort fallback from an invalid selector.

Without :all, return the last matching occurrence, or null when absent. With :all,
return all occurrences in wire order, or [] when absent. Array-valued forms remain
nested arrays under :all, not flattened. An invalid Date, MessageIds or URLs value
is a null occurrence; it does not remove that instance from the :all result.
Address forms use the established parser's bounded best-effort behavior; empty
address lists remain arrays. Missing fields still use the outer null/[] rules.

Use RFC8621 sections4.1.2.1–4.1.2.7 form/name rules, including permission to use
each parsed form on fields not defined in RFC5322/RFC2369. Do not classify every
List-/Resent-/X- prefix as a known field. Raw is valid for every field. Examples:
Date:asText and From:asDate reject; Date:asDate, From:asAddresses,
From:asGroupedAddresses, References:asMessageIds and List-Unsubscribe:asURLs are
valid. Custom field names retain the RFC's form flexibility.
Resent-Reply-To is a defined obsolete RFC5322 field, so it accepts Raw and the
two address forms, rather than the unrestricted custom-field forms.

Raw preserves bytes following the colon through the value's last nonterminating
octet, including leading whitespace and folding. Remove the terminating line
ending, drop NUL and replace invalid UTF-8 runs with U+FFFD. Canonical message
bytes are never repaired or rewritten. This deliberately corrects the current
mailparse raw-value helper's leading-space removal in explicit headers arrays.
Wire field-name spelling/order remains preserved.

Text follows RFC2047 placement/whitespace rules, unfolding and Unicode NFC;
invalid encoded-word placement must not be decoded. Drop encoded NUL/control
characters as specified. Reuse established parsing/charset helpers and the existing
locked unicode-normalization dependency via an explicit owning dependency, after
verifying its behavior. Do not implement Unicode normalization or a second MIME
tree parser. Address/group forms retain UTF-8 names and consecutive ungrouped
address grouping; message IDs omit CFWS/brackets; Date returns a valid equivalent
Date value or null; URL forms remove comments/brackets without fetching anything.
Language-tagged encoded words use the charset portion before the optional
`*language` suffix, following [RFC2231 section 5](https://www.rfc-editor.org/rfc/rfc2231.html#section-5).
The language label is metadata and does not become displayed text.
Concrete edge fixtures will establish helper behavior before claiming support.
MessageIds also accepts obsolete CFWS around the local-part/domain words, dots
and `@`, removing that CFWS without joining separate atoms. Quoted-string and
domain-literal data remain intact. This follows
[RFC5322 section 4.5.4](https://www.rfc-editor.org/rfc/rfc5322.html#section-4.5.4)
and [RFC8621 section 4.1.2.5](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.1.2.5);
the conservative write/threading key parser remains unchanged.

Email/get gains explicit ordered `headers` plus dynamic selectors. Email/parse's
explicit headers and fixed/default projections retain their current shape, with
dynamic selectors available in properties. Email/get still forces id into its
projection; parse still does not. Existing omission/null compatibility and all
other arguments remain unchanged. Neither method adds headers/selectors to its
default properties.

## MIME bodyProperties

Extend bodyProperties to accept the same selectors alongside the current12 fields
(the ten defaults plus headers and subParts).
Use each MIME node's own header block, not the outer Email's. Apply the requested
key spelling, last/all behavior and projection consistently to bodyStructure and
flat textBody/htmlBody/attachments. Multipart nodes may have selected headers;
their null partId/blobId and subParts behavior stay unchanged. No automatic
message/rfc822/global expansion, path renumbering or derived byte change.

The default ten body properties remain unchanged. Headers/subParts and dynamic
fields require explicit requests. Passing bodyProperties alone does not trigger
MIME reads when no MIME Email property was selected. A root-header-only Get never
traverses/decode-checks bodies. Requesting actual MIME/body properties retains
the current strict transfer/shape behavior, including invalidData for malformed
known encodings. Parse retains its existing per-item notParsable policy even for
a header-only projection, because it interprets and validates the message/tree.

## Authorization, work and errors

Preserve account Read/current actor checks and the live Email/account/hash relation
before I/O and after all work. Parse origins continue to inherit upload owner/expiry
and source deletion checks through d1/p_ routes. Keep the shared owned lease for
object access and uncancellable CPU work. No header URL/CID resolution, network
callback, new permission scope or source-table/object publication is introduced.

Metadata-only SummaryDTO and ordinary cached convenience-field reads stay PG-fast.
An explicit headers/selector request fetches the canonical source once; combined
root/MIME header views reuse that source instead of issuing separate raw loads.
For Get, retain max100 input IDs including duplicates and16MiB aggregate raw source
size across unique Emails, counting distinct logical Emails even if hashes match.
Emit each logical Email once in first-request order. The existing ordinary Get
already deduplicates this way; no duplicate-handling correction is needed there.
Header work and final response construction must not re-clone a payload for a
repeated input ID. Parse retains its existing100-input,
distinct-source/interpretation byte budgets and complete outcome partition.

Allow at most100 entries in properties and100 in bodyProperties, including
ordinary fields, with duplicates counting toward the request limit but an exact
duplicate response key emitted once. Existing supported Mailbox properties remain
unchanged; these extensions apply to Email/get/parse only. Header names have the
255-byte bound above. Every source header block retains64KiB/1024-line limits.

For Get calls opting into headers/selectors, use one64MiB cumulative work budget
across root/MIME preflight, transfer/text work and header projection; never reset
at a part or selector. Parse shares its existing64MiB budget with header work.
Charge the source block/value inspected and decoded/output bytes for each
selected occurrence/form before retaining its result. Charge each retained or
cloned formatted header result, including serialized UTF-8 key/value bytes,
escaping and nested header/address arrays, separately for every distinct requested
key and every root/body-node projection. Different-case keys for the same field
are distinct output keys and incur separate charges; decoder caching cannot waive
those charges. Reusing values in both bodyStructure and a flat list must charge
each retained output copy. Exact duplicate keys are emitted and charged once per
projection. Missing-value projections also charge their key/value representation.
Repeated projections cannot amplify an unbounded response. Existing Get calls without the new opt-in retain
their existing bounds and data behavior. Add numeric maxHeaderWorkBytes=67108864
and boolean headerProjections to the preview capability after qualification.

Invalid syntax, unknown properties/forms, disallowed form/name combinations and
count/type limits return invalidArguments before I/O. Cumulative budget failure
returns tooLarge with no partial response. A malformed root header block in Get
uses safe invalidData; malformed body transfer data does not affect a root-only
Get. Missing/deleted/revoked sources and infrastructure failures retain existing
safe get/parse error behavior and post-work source reconciliation. No parser
diagnostics, tokens or raw content enter logs; only existing finite method outcomes.

## Cached convenience fields and conformance gate

The existing persisted parsed metadata is an unversioned derived cache. It has
first-occurrence/legacy missing-value and normalization behavior; canonical selectors
have last-occurrence/RFC form semantics. Do not silently rewrite those rows, change
existing Email/thread IDs, rethread historical messages, or force every summary
read to fetch objects. The new decoder can use canonical headers without pretending
old cached convenience values are guaranteed equivalent.

Before advertising standard Mail, define a versioned cache/rebuild strategy,
resumable canonical-source reconstruction, query/search consistency, durable
state invalidation and client reconciliation for any repaired convenience values.
Raw bytes, IDs, flags, folders, grants and provider outcomes must remain preserved.
That maintenance/migration contract requires separate agreement. Until then this
slice is a vendor preview and explicitly does not claim convenience-field
equivalence or full RFC Mail conformance. Full-body caps, MIME creation, text
search, external-client credentials and native PostgreSQL parity stay separately
tracked.

## Acceptance and SDK boundary

Cover all seven forms/name rules, duplicate headers, absent/empty values, exact
requested casing, ordered nested :all results, raw folding/leading whitespace/NUL/
invalid UTF-8, encoded-word placement/charsets/NFC, grouped and empty addresses,
message-ID/date/URL failures and no remote fetch. Exercise MIME-node selectors,
existing p_/d1_ bytes and projections, count/work limits and source/permission races.
Prove root-header Get succeeds for a readable Email with a malformed body while
full MIME read still rejects. Prove ordinary summaries do not touch object storage
and no cache/state/row/object/source mutation occurs during projection.

The SDK should expose a separately typed header projection with validated selector
value unions and selected-key binding. A header-only object is not a full Email.
Raw mail.call retains exact native property semantics. Independent engine review,
actual SDK/S3 tests and preservation of seven accepted jobs precede any coordinated
fixture upgrade. No UI or outbound-send work is selected in this slice.

References: [RFC8621 header forms/properties](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.1.2),
[MIME body selectors](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.1.4),
[coverage inventory](jmap-completeness.md).
