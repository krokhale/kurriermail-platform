# Email/query boundary proposal

Design only, from reconciled main
`f0675aae292664a02718cfc1f6716e5f138ab330`. Email/query and
Email/queryChanges already dispatch. This proposes strict bounded inputs,
represented-number handling, truthful capacity/resync errors and one SDK query
result authority over the existing PostgreSQL predicates. It adds no search
index, store, schema, history, raw-object I/O or new method dispatch. No runtime
edit starts before exact joint agreement is frozen and recorded in issue #5.

## Current source and observed boundary

The existing query.rs selects only id/thread_id with LIMIT 10001. It evaluates
17 supported conditions and six comparators, then optionally collapses threads,
finds an anchor and windows results. SQL fragments are fixed and values bound.
The same transaction checks current account Read and captures Email state.
Matching text remains the existing PostgreSQL lower/literal-substring behavior
over honest cached conveniences. sentAt uses canonical2 tuples or the existing
bounded legacy fallback. Neither cache reconstruction nor new matching rules are
part of this slice.

A disposable one-test HTTP/PostgreSQL inventory probe passed in 1.148 s on the
unchanged main engine. It made no upload or Email/submission and cleaned up its
own database/processes. Observed current behavior:

| Request | Current result |
| --- | --- |
| omitted limit | limit 50 |
| limit null | limit 1000 |
| limit 1 | success |
| limit 1.0 | invalidArguments |
| collapseThreads null | accepted as false |
| compact UUID account alias | accepted, canonical account returned |
| queryChanges with unknown key, false maxChanges and false filter | cannotCalculateChanges |

The last row is unchecked request validation, not evidence of query history.
[Design evidence](evidence-email-query-design-2026-12-19.json) records source,
binary and private log hashes without fixture identities.

## Proposed request boundary

Email/query accepts only accountId, filter, sort, position, anchor, anchorOffset,
limit, calculateTotal and collapseThreads. Unknown method arguments, including
Mailbox tree flags and queryChanges-only keys, are invalidArguments even null or
false. Preserve outer Request forward-compatibility behavior; this is method-only.

| Argument | Proposed type/default |
| --- | --- |
| accountId | required protocol Id; canonical native-account choice below |
| filter | object or null; omitted/null means existing empty condition |
| sort | comparator array or null, at most four; omitted/null keeps receivedAt descending; explicit [] keeps UUID order |
| position | non-null Int, omitted 0 |
| anchor | protocol Id or null, omitted null |
| anchorOffset | non-null Int, omitted 0 |
| limit | UnsignedInt or null; retain existing omission/null policy unless explicitly amended below |
| calculateTotal | non-null Boolean, omitted false |
| collapseThreads | non-null Boolean, omitted false |

position, anchorOffset, limit, condition minSize/maxSize and queryChanges
maxChanges use the existing get::integer represented-number rule, only at these
selected fields. Keep exact integer-token fast paths. Decimal/exponent numbers
must be finite, integral and in the JSON safe range after the existing decoder;
negative zero represents zero. Signed fields allow -9007199254740991 through
9007199254740991; unsigned fields allow 0 through 9007199254740991. Reject fractions,
overflow, strings and Booleans; null is valid only at explicitly nullable fields.
Do not change the global JSON parser, Date/Parse/write decoders or digest material.
Near-boundary lexical precision already lost by that decoder remains a preview
limitation, not something this method can recover.

Malformed containers/member types/Id syntax/range fail invalidArguments before
capacity decisions. Current Read must precede execution, anchor/candidate lookup
and the final resync outcome. Static argument/filter/sort validation may precede
access, as with the qualified Mailbox/query boundary. No private cursor/history
lookup or existence disclosure is introduced. No implicit admin content access.

## Existing filter and comparator policy stays authoritative

Preserve the current condition names and semantics, with no new condition:

- inMailbox and inMailboxOtherThan (maximum 100 entries).
- before/after, minSize/maxSize and hasAttachment.
- hasKeyword/notKeyword and all/some/noneInThreadHaveKeyword.
- subject/from/to/cc/bcc.

There are exactly 17 condition names. Keep AND/OR/NOT, empty AND/NOT=true,
empty OR=false, depth eight and cumulative 64 object/condition units. Unknown
condition names remain unsupportedFilter; malformed supported shapes/null leaves
or complexity violations remain invalidArguments. All live same-account thread
members still participate in thread flags. Positive/negative foreign-folder tests
remain metadata predicates, never access authority.

Retain the existing UUID decoder behavior at mailbox condition leaves, existing
Date filter lexer/storage comparison, 1024-byte/no-NUL used text/keyword bounds,
literal SQL-looking/wildcard strings and current cached-header matching. Do not
silently apply Import/Copy Date policy, new token/phrase matching, Unicode folding,
body search, arbitrary header search or creation-reference traversal. Native leaf
UUID aliases and missing filter creation references remain explicit preview gaps;
typed helpers may retain a narrower canonical-UUID input policy.

Keep receivedAt/size/sentAt/hasKeyword/allInThreadHaveKeyword/
someInThreadHaveKeyword comparators, at most four, existing keyword requirements,
null placement and ascending/descending behavior, followed by UUID ascending ties.
isAscending remains non-null Boolean default true. Preserve current optional
keyword/collation null compatibility; structurally valid string collations are
ignored for these non-string sort properties. Non-string collation is invalid,
not silently ignored; correct the old query-contract wording. Unsupported property
names remain unsupportedSort. No added from/to/subject sort or cache rewrite.

## Windows, capacity, state and response

Preserve filtering/sorting before collapse, then anchor, then window. An anchor
overrides a valid position; a valid anchorOffset is ignored without an anchor.
Unknown/nonmatching anchor means anchorNotFound. Negative effective positions
clamp to zero, including positions relative to the total; positions beyond the
end return an empty list. Keep limit zero and the maximum enforced limit 1000.

Use checked safe-range arithmetic for the response position. Proposed preview
edge: an anchor plus a valid safe offset yielding a positive position above the
safe range is invalidArguments rather than emitting an unsafe JSON integer.
This matches the qualified Mailbox boundary without inventing a clamp.

The existing 10000 matching UNCOLLAPSED candidate guard remains, including when
many candidates collapse to one thread. One fixed-column SELECT with its sentinel
still owns selection/count admission. Change its misleading unsupportedFilter
overflow to explicit tooManyObjects; no silent truncation or requestTooLarge.
No full parsed JSON is transferred and no cap-then-unguarded-payload query is
added. This bounds materialized candidates, not PostgreSQL scan/CPU/latency; no
index or scale claim is selected.

Keep query-v3-Email, opaque current-state production, canonical cache/date policy
and conservative account invalidation unchanged. No policy bump for this input
boundary alone; no query-argument hash/history. Ordinary methods can interleave
between calls, even within a Request; no cross-call snapshot promise.

Native responses retain accountId, queryState, canCalculateChanges=false,
nonnegative safe position, unique canonical ids in exact query order and the
enforced limit (0..1000). total is included only when calculateTotal=true and is
the post-collapse total, at most 10000. A large position with empty ids may exceed
total; that is not an invalid window. No method/state/object mutation occurs.

## Email/queryChanges is explicit full resync

Accept only accountId, filter, sort, sinceQueryState, maxChanges, upToId,
calculateTotal and collapseThreads. Reuse the same supported filter/sort grammar;
reject query-only windows, Mailbox tree flags and all other keys even null/false.
sinceQueryState is required String, at most2048 UTF-8 bytes, including an empty
unknown token. maxChanges is UnsignedInt|null, omitted/null default null (zero is
valid here, unlike object /changes). upToId is protocol Id|null default null.
calculateTotal and collapseThreads are non-null Booleans default false.

After static validation and current account Read, always cannotCalculateChanges.
Do not parse/lookup any query token, invent empty diffs or expose total/history/
old/new states. Unknown, old and currently issued bounded tokens all resync.
Invalid syntax/unsupported filters/sorts and revoked access are not disguised as
a generic resync. Durable object /changes remains separately usable.

## Discovery and SDK proposal

Keep existing method/advancedQuery negotiation; no new Boolean gate is needed for
the unchanged supported query semantics. Add numeric maxEmailQueryCandidates=10000
and maxEmailQueryLimit=1000 outside features after checked implementation. Session
state changes with capabilities; query-v3 tokens and object states do not.

One owning queries.ts can move the existing filter/input/result schemas from
mail.ts, compose queryMessages into createMailClient and expose the same concrete
result binder to the existing seven-call getMailboxPage. Preserve public names,
signatures/types/reexports, one transport and no retry/split. Do not add a typed
queryChanges helper whose only result is failure.

Proposed native typed guard: canonical lowercase account/folder/anchor UUID
inputs, safe numeric fields, exact account binding, nonempty UTF-8 state <= 2048,
safe position/counts, canonical unique ids in wire order, ids length <= known
effective request bound and <= returned limit if present. Retain optional limit
and total; require total when requested, reject a nonempty window extending past
a supplied total, but allow empty positions beyond total. Do not demand state
advancement across pure reads or equal states across different method calls.

The page applies that same binder to every query alias, then the existing complete
Get-partition guard to selected Email IDs and derived first-order unique Thread
IDs. Preserve separate query/Email/Thread states, order and missing selections.
Full Thread membership is not restricted to selected Email IDs. No invented
empty MIME fields, raw/body fetch, silent drop or atomic-snapshot claim.

## Compatibility choices to agree before freeze

1. **Limit default recommendation: retain omitted 50 / null 1000 in this narrow slice.**
   This preserves the frozen preview and caller results. It is an explicit
   RFC-default compatibility exception: RFC8620 treats omission as null for this
   nullable argument. Alternative requires an explicit amendment: both become 1000,
   with typed queryMessages sending explicit 50 for its historical default. No
   silent default change is proposed. The SDK binder must use the agreed choice
   and document any stricter native subset on future standard servers.
2. **Account recommendation: canonical native account IDs**, matching the newer
   Get/Mailbox query boundaries; syntactically valid aliases return accountNotFound.
   This intentionally tightens the observed compact-account alias behavior. Keep
   filter-leaf UUID aliases unchanged to preserve predicate semantics.
3. **Selected validity/error amendments:** non-null numeric/Boolean arguments,
   represented-number acceptance, safe response positions, strict resync args and
   tooManyObjects for the existing candidate cap. Existing valid filters, sort,
   cache values, state policy and returned ordering remain unchanged.

Freeze these choices jointly and record the exact revision before code. Tests
must cover raw numeric spellings/unsafe bounds, omitted/null/empty cases, unknown
keys and native aliases, truth/order/collapse/window equivalence,10000 / 10001 cap,
current Read/resync, query→deleted-selection Get and typed malformed envelopes.
Use only disposable/new synthetic scopes and a later separately reviewed
preserving handoff. Runtime217 and seven provider records remain untouched at
this proposal; no sends, maintenance, UI or production work.

References: [RFC8620 query](https://www.rfc-editor.org/rfc/rfc8620.html#section-5.5),
[queryChanges](https://www.rfc-editor.org/rfc/rfc8620.html#section-5.6),
[Email query](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.4) and
[Email queryChanges](https://www.rfc-editor.org/rfc/rfc8621.html#section-4.5).
