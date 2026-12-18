CREATE TABLE engine_mail_mutations (
    account_id UUID NOT NULL, tenant_id UUID NOT NULL, principal_id UUID NOT NULL,
    mutation_id UUID NOT NULL, fingerprint TEXT NOT NULL CHECK(fingerprint ~ '^[a-f0-9]{64}$'),
    result JSONB NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY(account_id,principal_id,mutation_id),
    FOREIGN KEY(account_id,tenant_id) REFERENCES engine_accounts(id,tenant_id),
    FOREIGN KEY(tenant_id,principal_id) REFERENCES engine_members(tenant_id,principal_id)
);
CREATE TABLE engine_submissions (
    id UUID PRIMARY KEY, account_id UUID NOT NULL, tenant_id UUID NOT NULL,
    principal_id UUID NOT NULL, identity_id UUID NOT NULL,
    email_id UUID NOT NULL, thread_id UUID NOT NULL,
    source_hash TEXT NOT NULL CHECK(source_hash ~ '^[a-f0-9]{64}$'),
    delivery_hash TEXT NOT NULL CHECK(delivery_hash ~ '^[a-f0-9]{64}$'),
    envelope JSONB NOT NULL CHECK(jsonb_typeof(envelope)='object'),
    status TEXT NOT NULL DEFAULT 'queued' CHECK(status IN ('queued','delivered','failed')),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts>=0),
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(), error_code TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(), completed_at TIMESTAMPTZ,
    UNIQUE(id,tenant_id),
    FOREIGN KEY(account_id,tenant_id) REFERENCES engine_accounts(id,tenant_id),
    FOREIGN KEY(identity_id,account_id,tenant_id) REFERENCES engine_addresses(id,account_id,tenant_id),
    FOREIGN KEY(tenant_id,principal_id) REFERENCES engine_members(tenant_id,principal_id),
    CHECK(error_code IS NULL OR error_code IN ('permissionRevoked','recipientUnavailable'))
);
CREATE INDEX engine_submission_pending ON engine_submissions(next_attempt_at,id) WHERE status='queued';
CREATE TABLE engine_submission_recipients (
    submission_id UUID NOT NULL, tenant_id UUID NOT NULL, account_id UUID NOT NULL,
    address_id UUID NOT NULL, email TEXT NOT NULL,
    PRIMARY KEY(submission_id,email),
    FOREIGN KEY(submission_id,tenant_id) REFERENCES engine_submissions(id,tenant_id),
    FOREIGN KEY(address_id,account_id,tenant_id) REFERENCES engine_addresses(id,account_id,tenant_id)
);
-- Historical IDs remain valid history after a user deletes the delivered Email.
CREATE TABLE engine_submission_deliveries (
    submission_id UUID NOT NULL REFERENCES engine_submissions(id),
    account_id UUID NOT NULL REFERENCES engine_accounts(id), email_id UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(), PRIMARY KEY(submission_id,account_id)
);
ALTER TABLE engine_changes DROP CONSTRAINT engine_changes_object_type_check;
ALTER TABLE engine_changes ADD CONSTRAINT engine_changes_object_type_check
    CHECK(object_type IN ('Email','Mailbox','Thread','Identity','EmailSubmission'));
