# Identity and submission read envelopes

The server SDK preserves account, state, objects and missing IDs for the existing
Identity/get and EmailSubmission/get methods. This closes a typed result-binding
gap without adding an engine method, store, schema or capability. The selected
scope was recorded in [issue 5](https://github.com/krokhale/kurriermail-platform/issues/5#issuecomment-7862177878).

`mail.getIdentities(actor, session, accountId, ids = null)` returns the eight current
identity fields: id, name, email, replyTo, bcc, textSignature, htmlSignature and
mayDelete. `getSubmissions` returns the existing minimal status projection: id,
emailId, identityId, undoStatus and kurrierDelivery. Both return accountId, opaque
state, list and notFound. They explicitly request their supported properties.

Account/target IDs use canonical lowercase UUIDs. An explicit input accepts at most
100 IDs before first-occurrence deduplication. Every unique requested ID must
appear exactly once in either the object list or notFound. Null/all requests
require unique object IDs and an empty notFound list; empty inputs still return a
state envelope. Neither operation promises that list order matches input order.
Unknown diagnostic descriptions are discarded; no helper retries a request.

The existing `identities()` still returns only id/name/email objects. The existing
`submission()` still returns one status object or notFound, now requiring its exact
requested account and ID. A foreign or malformed successful response is an
invalidResponse, not a usable status for another resource.

Current engine limits remain explicit. Identity/get requires Modify and returns
only active Send-as identities; its state describes the actor-visible full list,
independently of requested IDs. Its total-authorized count limit is checked before
filtering, so a subset can still yield tooManyIdentities. Submission/get requires
Read; the matching bounded-Get engine reports requestTooLarge for null/all above
100 rather than silent truncation. tooManyObjects remains a safe legacy code.
These safe errors remain distinct. Identity/Submission changes and push are not
added by these read methods; callers retain bounded status polling.

Verification includes 69 owning SDK tests, package/web type checks, a committed
synthetic identity-grant/read journey and a separate read-only provider verifier.
The synthetic journey checks full/null/empty/duplicate/missing IDs, stable state
across projections, current Send-as revocation, Modify versus Read enforcement and
stale-session grant denial. It creates and finally disables only a new tenant;
it creates no submissions. Existing SES jobs are read in account-bound batches
and through the validated single-status wrapper, with raw-byte/thread/status
comparison against prior receipts and zero sends. The synthetic journey passed
in 284.4595ms; all seven existing SES jobs were also read in two account-bound
batches and verified through the single-status wrapper. See the
[source-attributed evidence](evidence/submission-reads-integration.json) and
[owning PR](https://github.com/krokhale/kurriermail-platform/pull/25) for assigned review.

UI work is deferred. No complete standard Identity/Submission behavior, external
JMAP credential interoperability or production qualification is claimed.
