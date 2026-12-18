# Architecture status

This is design direction, not an inventory of implemented capabilities.

## Agreed direction

- Build fresh in this repository, using the old UI and features as guidance.
- Offer paid hosted mail; external IMAP/SMTP account aggregation is excluded.
- Reuse the independent TypeScript Auth service for identity, sign-in, sessions
  and federation. Its import and dependencies have not been implemented here.
- Keep workspaces, invitations, billing, plans and administration in the product layer.
- The Rust engine owns canonical mail data, operations, protocol access, mail
  permission enforcement and durability. It remains independently built/deployed.
- Use a TypeScript SDK for user-scoped JMAP and server-side management workflows.
  Exact capabilities, delegation, interfaces and identifiers need engine agreement.
- Distinguish users/principals, mail accounts, addresses/aliases and access grants.
  Shared email IDs expose the same underlying account state to assigned users;
  workspace ownership does not silently imply access to all mailbox content.
- Prefer a smaller product worker; Rust is preferred where practical. Engine and
  product job ownership must be agreed rather than duplicated.
- Start with SES sending/receiving and consider S3 permanent message storage,
  keeping provider/storage replacement possible. CloudFront's role requires
  evaluation. Dedicated Kurriermail resources can be provisioned when selected.
- Follow BCDF conventions, including its newer Beta Lab logging integration,
  without inheriting its clinical, multi-product or native-app implementation.

## Deferred to engine collaboration

Do not scaffold engine directories or a Cargo workspace yet. Inspect the engine
with its lead before choosing locations, crate boundaries, toolchain, dependency
versions or service wiring. Confirm current capabilities rather than inferring
them from the architecture proposal.

Agree the Auth delegation and account/grant model; JMAP and management contracts;
message/change identifiers; realtime reconciliation; storage streaming and byte
integrity; limits/usage; provider feedback; durable job/retry ownership; and Rust
logging integration. Calendar/contact capabilities need their own agreement.

## First integration candidate

Prove paid eligibility and domain setup → DNS readiness → email ID/account creation
→ user access assignment → receive/read/send → live updates and reconnect
reconciliation → revocation across web and external protocols. Include shared
account state and partial-failure recovery in the agreed acceptance criteria.

The old product stays operational during development. Customer/data migration,
commercial continuity, cutover and retirement require explicit scope and evidence;
this bootstrap neither changes nor certifies them.
