# Isolated development mail resources

Selected scope: [issue6](https://github.com/krokhale/kurriermail-platform/issues/6).
This template provisions only a new `kurriermail-platform-dev` stack in `eu-west-1`.
It does not deploy the application/engine, activate receiving, publish DNS or grant
any person a new credential. Account IDs, actual resource ARNs, queue URLs and
Cloudflare records belong in private local deployment records, outside Git.

The reviewed template has now been applied through an inspected21-addition change
set. Resource readback, domain/DKIM verification and the dedicated MX/receipt-rule
activation passed; all32 original DNS records and the existing us-east-1 routing
were preserved. [Infrastructure evidence](evidence-2026-12-18.json) separates this
from the engine/provider mail journey, which remains unqualified at this checkpoint.

Read-only inventory found an existing active catch-all receipt rule in us-east-1.
Leave that region and all existing buckets/identities untouched. At inventory time,
eu-west-1 had no active receipt rule set, no receipt rule sets and no Kurrier
identities; `engine-dev.kurriermail.com` had no exact DNS records. Recheck before
each change. Ireland supports SES receiving. [AWS regional endpoints](https://docs.aws.amazon.com/general/latest/gr/ses.html).

## Resources and trust

- Separate private, versioned, AES256-encrypted permanent and arrival S3 buckets.
  Public access is blocked, ACLs disabled, TLS required. Both buckets are retained
  on stack deletion/replacement. No message expiration is configured; only incomplete
  multipart uploads expire. No existing filesystem metadata is pointed at S3.
- A dedicated SES identity, sending configuration set and inactive receipt-rule set.
  The sole rule matches the exact dev subdomain, requires TLS and saves raw MIME
  under `inbound/` before an SNS notification. The bucket policy allows only this
  account/rule to write that prefix and the SES setup notification object.
- Separate inbound/feedback SNS topics, SQS queues and DLQs. SES topic publishing is
  bounded to the owned receipt rule or configuration-set ARN. SQS accepts SNS sends
  only from its corresponding topic/account. Keep the SNS envelope for source and
  notification identity; the engine must validate configured queue/topic/bucket/prefix
  rather than follow URLs from a notification. No public webhook is introduced.
- Queues use managed encryption,120-second visibility,20-second long polling,
  five receives before DLQ and14-day retention. Queue retention is finite; retained
  arrival objects and durable ingest records must support explicit recovery/backfill.
  Extending visibility or quarantine is the worker's responsibility.
- Resource names and supported tags identify `dev`/`kurriermail`. There are no IAM
  users, roles, access keys, public CDN distributions or application listeners.

SES provides a raw S3 receipt plus notification metadata through the S3 action.
Use its envelope recipients and exact bucket/key, not MIME To/Cc as a routing
authority. [AWS S3 action](https://docs.aws.amazon.com/ses/latest/APIReference/API_S3Action.html).
Feedback topic policy follows the configuration-set source ARN contract.
[AWS SNS event destination](https://docs.aws.amazon.com/ses/latest/dg/event-publishing-add-event-destination-sns.html).

## Apply in stages

1. Verify the actual AWS identity/account, explicitly select eu-west-1, recheck the
   regional active rules/stack/domain DNS and record their pre-change fingerprints.
2. Run `cfn-lint --region eu-west-1 --template infra/dev/mail.yaml` and AWS
   `cloudformation validate-template`. Create a change set for the exact new stack
   with `Environment=dev` and `Project=kurriermail` tags, inspect every proposed
   action and execute only the reviewed additions. Reuse an owned stack only after
   checking its identity/tags; never replace another stack or activate its rules.
3. Save stack outputs privately. Add only the three returned DKIM CNAMEs, unproxied,
   under the dedicated subdomain using the authorized DNS helper. Require existing
   exact records to be absent or already identical. Verify SES domain/DKIM readiness.
   [AWS domain verification outputs](https://docs.aws.amazon.com/AWSCloudFormation/latest/TemplateReference/aws-resource-ses-emailidentity.html).
4. Add only the dev subdomain's MX to the regional inbound endpoint. Before activation,
   require that the region's active rule set is absent or exactly this owned stack;
   otherwise stop this stage and preserve existing routing. Activate only the owned
   rule set. Verify rule recipients/actions, DNS and unchanged unrelated fingerprints.
5. Use a new isolated provider-fixture database/store and synthetic addresses within
   the verified dev domain. Verify storage/readback, receive/send/feedback and duplicate
   notification/restart recovery before connecting any product workflow to it.

CloudFormation does not activate the receipt-rule set. DNS and activation remain
separate, checked operations. The current account is in the SES sandbox; do not
request production access or send to unverified people as part of this setup.

## Engine acceptance boundary

The engine owns provider/storage configuration and durable jobs. Inbound processing
publishes and verifies permanent bytes, then commits routing, mail/change/audit data
and a provider receipt atomically before acknowledging SQS. A receipt/object replay
must not create another delivery; separate legitimate deliveries remain distinct.
Unknown routes/oversize/poison events require explicit quarantine or DLQ status and
retained source bytes. SES can receive larger messages than the current16MiB engine
limit; never truncate or silently discard them.

Outbound work persists an attempt before provider I/O. The SES send client must not
silently retry an ambiguous acceptance; queue, provider acceptance and recipient
delivery are distinct. Prefer SESv2 raw submission for the engine's size boundary.
SES rewrites Message-ID/Date; retain canonical Sent bytes and bind exact wire/provider
identifiers only from authenticated evidence. [AWS raw send behavior](https://docs.aws.amazon.com/ses/latest/APIReference/API_SendRawEmail.html).

No full JMAP conformance, production deployment, existing-store cutover or native
PostgreSQL protocol parity is implied by resource creation. The product SDK remains
the stable interface and all transports use the same engine operations/grants.
