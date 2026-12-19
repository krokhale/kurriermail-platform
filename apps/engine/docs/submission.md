# Submission receipts and retry contract

The current transport captures synthetic messages locally. No receipt implies provider acceptance, remote delivery or inbox placement.

Each accepted SMTP DATA transaction gets a new opaque UUID receipt. Original bytes and its `submission_replies` row commit together before the server writes `250 2.0.0 Captured as UUID`. The journal associates a server session with the receipt and tracks `pending`, `written` or `uncertain`. Older captured rows have no reply journal and remain legacy/unknown; migrations do not invent an acknowledgement.

- `pending`: capture committed but the process has not recorded a transport outcome; includes a crash between commit, reply and journal update.
- `written`: reply was handed to the server TLS transport. This is **not proof the client received it**.
- `uncertain`: reply write/flush failed or timed out; it may have been partly transmitted.

A failed reply never deletes accepted bytes or generates a contradictory failure reply on the same transaction. A journal-update failure leaves the receipt pending and emits a payload-free diagnostic. Only fixed command names, statuses and opaque IDs are logged; never SMTP arguments, passwords, Message-IDs or content. Reply writes are bounded.

## Duplicate attempts

SMTP offers no universal client-supplied idempotency key. A disconnect after DATA commit but before the client sees success can lead to a second accepted transaction with identical content. RFC 5321 section 4.5.3.2.6 explicitly describes this ambiguity. Intentional repeated submissions are also valid, so this engine does not discard messages based only on content or Message-ID.

The verified-TLS test proxy in tests/smtp_proxy.py deliberately drops an accepted DATA reply. The independent client observes a failure and retries; both accepted attempts retain exact bytes, separate receipt/session IDs, and honest server-side `written` states even though one reply did not reach the client. A second deliberately repeated transaction also remains a separate attempt. These tests distinguish transaction duplication from duplicating work within a single capture.

Issue #7's original native S3 send had two identical captures and one Sent copy before session/reply instrumentation. Its precise trigger cannot be reconstructed from those old rows. A subsequent instrumented native send had one DATA and one capture. Do not retrospectively label the original event a proven network retry or engine double insert.

## Before a real outbound transport

Persist the delivery work/receipt atomically and make retries of **the same receipt** idempotent. A future application API must accept a scoped explicit idempotency key and reject key/body conflicts. This does not magically deduplicate separate SMTP retries. Provider request/acceptance uncertainty, attempts and recipient outcomes require their own durable model and reconciliation tests. No live transport is enabled by the capture table or by reply journaling.

Reference: [RFC 5321 §4.5.3.2.6](https://www.rfc-editor.org/rfc/rfc5321.html#section-4.5.3.2.6).

The [mail failure/recovery hardening](mail-failure-recovery.md) adds partial DATA, rejected capture, failed Sent storage, crash-before-acknowledgement-consumption and draft-preservation cases. Its lost-reply handoff explicitly retains two accepted receipts and one client-created Sent copy after a retry; those are separate facts. See the [internal-pilot gates](internal-pilot-readiness.md) for the remaining native qualifications.

An authenticated, preview-first [operator recovery command](submission-recovery.md) can restore the exact bytes of an existing captured receipt to Sent and optionally retire one checksum-guarded draft into recoverable Trash. Its durable repeat journal does not create or deduplicate SMTP submissions. The [native follow-up](client-sent-recovery-followup.md) verifies Outlook repair and Thunderbird leftover-draft cleanup while retaining client automatic-retry limitations.

The [uncertain-reply qualification](uncertain-smtp-pilot.md) adds end-to-end cases 51–53: downstream success loss with honest `written`, a failed journal update with an actually received success but retained `pending`, and a failed post-commit transport write with durable `uncertain`. Each preserves the existing receipt through restart and authenticated Sent/draft recovery without resending. Native retry/timeout policy remains separately unqualified.
