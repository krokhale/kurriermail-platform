# Disposable DAV regression fixtures

`apple-daily.ics`, `apple-future.ics` and `apple-all-day.ics` were created by Apple Calendar on 18 December 2026 in the isolated Engine Recurrence QA calendar. The daily resource includes a single exception; the future resource is Apple’s split-series representation with a deleted occurrence. They are native format evidence, not copied reference-server implementation. They contain synthetic titles/UIDs and timezone definitions, with no attendees, organizers or personal addresses. Git attributes preserve their native CRLF wire bytes and treat CR as part of the line ending. Protocol tests upload them into disposable profiles and verify dates around the split/deletion.

`contact-photo.png` is an agent-generated 128×128 RGB checkerboard with valid PNG chunk checksums, used for synthetic photo negotiation and native rendering. It depicts no person and contains no private metadata.
