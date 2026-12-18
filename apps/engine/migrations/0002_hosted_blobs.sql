CREATE TABLE engine_storage_configuration (
    application TEXT PRIMARY KEY REFERENCES engine_applications(id),
    identity TEXT NOT NULL
);
CREATE TABLE engine_uploads (
    id UUID PRIMARY KEY, tenant_id UUID NOT NULL, account_id UUID NOT NULL, principal_id UUID NOT NULL,
    blob_hash TEXT NOT NULL CHECK(blob_hash ~ '^[a-f0-9]{64}$'),
    size BIGINT NOT NULL CHECK(size BETWEEN 0 AND 16777216), content_type TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL DEFAULT (now()+interval '1 hour'),
    FOREIGN KEY(account_id,tenant_id) REFERENCES engine_accounts(id,tenant_id),
    FOREIGN KEY(tenant_id,principal_id) REFERENCES engine_members(tenant_id,principal_id)
);
CREATE INDEX engine_uploads_expiry ON engine_uploads(expires_at);
