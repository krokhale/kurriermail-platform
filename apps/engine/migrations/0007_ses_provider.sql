-- Additive provider state. Existing internal jobs and all identifiers remain intact.
CREATE TABLE engine_provider_instances (
    id UUID PRIMARY KEY, application TEXT NOT NULL, tenant_id UUID NOT NULL,
    external_key TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind='ses'),
    fingerprint TEXT NOT NULL CHECK(fingerprint ~ '^[a-f0-9]{64}$'),
    domain TEXT NOT NULL, aws_account_id TEXT NOT NULL CHECK(aws_account_id ~ '^[0-9]{12}$'),
    region TEXT NOT NULL CHECK(region='eu-west-1'), active BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE(application,external_key), UNIQUE(id,tenant_id), UNIQUE(tenant_id),
    FOREIGN KEY(tenant_id,application) REFERENCES engine_tenants(id,application)
);
ALTER TABLE engine_submissions ADD COLUMN transport TEXT NOT NULL DEFAULT 'internal'
    CHECK(transport IN ('internal','ses'));
ALTER TABLE engine_submissions ADD COLUMN provider_instance_id UUID;
ALTER TABLE engine_submissions ADD FOREIGN KEY(provider_instance_id,tenant_id)
    REFERENCES engine_provider_instances(id,tenant_id);
ALTER TABLE engine_submissions ADD CHECK((transport='ses')=(provider_instance_id IS NOT NULL));
ALTER TABLE engine_submissions ADD COLUMN provider_message_id TEXT CHECK(length(provider_message_id)<=2048);
ALTER TABLE engine_submissions ADD COLUMN provider_accepted_at TIMESTAMPTZ;
ALTER TABLE engine_submissions ADD COLUMN recipient_results JSONB NOT NULL DEFAULT '{}'
    CHECK(jsonb_typeof(recipient_results)='object');
ALTER TABLE engine_submissions DROP CONSTRAINT engine_submissions_status_check;
ALTER TABLE engine_submissions ADD CHECK(
    (transport='internal' AND status IN ('queued','delivered','failed')) OR
    (transport='ses' AND status IN ('queued','dispatching','providerAccepted','delivered','deliveryIssue','failed','uncertain'))
);
ALTER TABLE engine_submissions DROP CONSTRAINT engine_submissions_error_code_check;
ALTER TABLE engine_submissions ADD CHECK(error_code IS NULL OR
    (transport='internal' AND error_code IN ('permissionRevoked','recipientUnavailable')) OR
    (transport='ses' AND error_code IN ('permissionRevoked','senderUnavailable','domainNotReady',
    'providerThrottled','providerRejected','providerUnavailable','acceptanceUncertain',
    'recipientBounced','recipientComplained','deliveryDelayed','internalFailure')));
CREATE TABLE engine_provider_attempts (
    id UUID PRIMARY KEY, submission_id UUID NOT NULL, tenant_id UUID NOT NULL,
    instance_id UUID NOT NULL, ordinal INTEGER NOT NULL CHECK(ordinal>0),
    source_hash TEXT NOT NULL CHECK(source_hash ~ '^[a-f0-9]{64}$'),
    envelope_hash TEXT NOT NULL CHECK(envelope_hash ~ '^[a-f0-9]{64}$'),
    status TEXT NOT NULL CHECK(status IN ('dispatching','accepted','rejected','uncertain')),
    lease_until TIMESTAMPTZ NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    completed_at TIMESTAMPTZ, provider_message_id TEXT CHECK(length(provider_message_id)<=2048),
    error_code TEXT CHECK(error_code IN ('domainNotReady','providerThrottled','providerRejected',
        'providerUnavailable','acceptanceUncertain','internalFailure')),
    UNIQUE(submission_id,ordinal), UNIQUE(id,tenant_id),
    FOREIGN KEY(submission_id,tenant_id) REFERENCES engine_submissions(id,tenant_id),
    FOREIGN KEY(instance_id,tenant_id) REFERENCES engine_provider_instances(id,tenant_id)
);
CREATE INDEX engine_attempt_expiry ON engine_provider_attempts(lease_until) WHERE status='dispatching';
CREATE INDEX engine_attempt_provider_id ON engine_provider_attempts(instance_id,provider_message_id);
CREATE TABLE engine_ingest_receipts (
    id UUID PRIMARY KEY, instance_id UUID NOT NULL, tenant_id UUID NOT NULL,
    receipt_id TEXT NOT NULL CHECK(length(receipt_id) BETWEEN 1 AND 2048),
    source_bucket TEXT NOT NULL, source_key TEXT NOT NULL CHECK(length(source_key) BETWEEN 1 AND 2048),
    source_version TEXT CHECK(length(source_version) BETWEEN 1 AND 2048),
    source_hash TEXT CHECK(source_hash ~ '^[a-f0-9]{64}$'), source_size BIGINT CHECK(source_size>=0),
    event_hash TEXT NOT NULL CHECK(event_hash ~ '^[a-f0-9]{64}$'),
    event_blob_hash TEXT CHECK(event_blob_hash ~ '^[a-f0-9]{64}$'),
    envelope JSONB NOT NULL CHECK(jsonb_typeof(envelope)='array'),
    verdicts JSONB NOT NULL CHECK(jsonb_typeof(verdicts)='object'),
    outcomes JSONB NOT NULL DEFAULT '{}' CHECK(jsonb_typeof(outcomes)='object'),
    status TEXT NOT NULL CHECK(status IN ('pending','imported','partial','quarantined')),
    error_code TEXT CHECK(error_code IN ('sourceMissing','sourceConflict','objectTooLarge','invalidMessage',
        'malwareDetected','scanUnavailable','receiptUnroutable','tenantInactive','notificationInvalid',
        'configurationMismatch','storageUnavailable','internalFailure')),
    anomaly_code TEXT CHECK(anomaly_code IN ('sourceConflict','notificationInvalid','configurationMismatch')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(), completed_at TIMESTAMPTZ,
    UNIQUE(instance_id,receipt_id), UNIQUE(instance_id,source_bucket,source_key), UNIQUE(id,tenant_id),
    FOREIGN KEY(instance_id,tenant_id) REFERENCES engine_provider_instances(id,tenant_id)
);
-- Historical Email IDs have no live-Email FK: deletion does not permit redelivery.
CREATE TABLE engine_ingest_deliveries (
    receipt_id UUID NOT NULL, tenant_id UUID NOT NULL, account_id UUID NOT NULL,
    email_id UUID NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY(receipt_id,account_id),
    FOREIGN KEY(receipt_id,tenant_id) REFERENCES engine_ingest_receipts(id,tenant_id),
    FOREIGN KEY(account_id,tenant_id) REFERENCES engine_accounts(id,tenant_id)
);
CREATE TABLE engine_provider_feedback (
    id UUID PRIMARY KEY, instance_id UUID NOT NULL, tenant_id UUID NOT NULL,
    event_hash TEXT NOT NULL CHECK(event_hash ~ '^[a-f0-9]{64}$'),
    sns_message_id TEXT NOT NULL CHECK(length(sns_message_id) BETWEEN 1 AND 2048),
    provider_message_id TEXT NOT NULL CHECK(length(provider_message_id) BETWEEN 1 AND 2048),
    attempt_id UUID, event_type TEXT NOT NULL CHECK(event_type IN
        ('Send','Delivery','Bounce','Complaint','Reject','DeliveryDelay','Rendering Failure')),
    event_time TIMESTAMPTZ NOT NULL, outcomes JSONB NOT NULL CHECK(jsonb_typeof(outcomes)='object'),
    status TEXT NOT NULL CHECK(status IN ('orphan','processed','conflicting')),
    event_blob_hash TEXT NOT NULL CHECK(event_blob_hash ~ '^[a-f0-9]{64}$'),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE(instance_id,event_hash),
    FOREIGN KEY(instance_id,tenant_id) REFERENCES engine_provider_instances(id,tenant_id),
    FOREIGN KEY(attempt_id,tenant_id) REFERENCES engine_provider_attempts(id,tenant_id)
);
CREATE INDEX engine_feedback_orphans ON engine_provider_feedback(instance_id,created_at) WHERE status='orphan';
