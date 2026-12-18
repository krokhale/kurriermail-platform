CREATE TABLE engine_applications (
    id TEXT PRIMARY KEY CHECK (length(id) BETWEEN 1 AND 128)
);
CREATE TABLE engine_tenants (
    id UUID PRIMARY KEY, application TEXT NOT NULL REFERENCES engine_applications(id),
    external_key TEXT NOT NULL, display_name TEXT NOT NULL, active BOOLEAN NOT NULL,
    version BIGINT NOT NULL DEFAULT 1, UNIQUE(application,external_key), UNIQUE(id,application)
);
CREATE TABLE engine_principals (
    id UUID PRIMARY KEY, application TEXT NOT NULL REFERENCES engine_applications(id),
    external_key TEXT NOT NULL, auth_issuer TEXT NOT NULL, auth_subject TEXT NOT NULL,
    active BOOLEAN NOT NULL, version BIGINT NOT NULL DEFAULT 1,
    UNIQUE(application,external_key), UNIQUE(application,auth_issuer,auth_subject), UNIQUE(id,application)
);
CREATE TABLE engine_members (
    tenant_id UUID NOT NULL, principal_id UUID NOT NULL, application TEXT NOT NULL,
    active BOOLEAN NOT NULL, version BIGINT NOT NULL DEFAULT 1,
    PRIMARY KEY(tenant_id,principal_id),
    FOREIGN KEY(tenant_id,application) REFERENCES engine_tenants(id,application),
    FOREIGN KEY(principal_id,application) REFERENCES engine_principals(id,application)
);
CREATE TABLE engine_accounts (
    id UUID PRIMARY KEY, tenant_id UUID NOT NULL REFERENCES engine_tenants(id),
    external_key TEXT NOT NULL, display_name TEXT NOT NULL, active BOOLEAN NOT NULL,
    version BIGINT NOT NULL DEFAULT 1, change_state BIGINT NOT NULL DEFAULT 0,
    UNIQUE(tenant_id,external_key), UNIQUE(id,tenant_id)
);
CREATE TABLE engine_addresses (
    id UUID PRIMARY KEY, tenant_id UUID NOT NULL, account_id UUID NOT NULL,
    external_key TEXT NOT NULL, email TEXT NOT NULL UNIQUE, active BOOLEAN NOT NULL,
    version BIGINT NOT NULL DEFAULT 1, UNIQUE(tenant_id,external_key), UNIQUE(id,account_id,tenant_id),
    FOREIGN KEY(account_id,tenant_id) REFERENCES engine_accounts(id,tenant_id)
);
CREATE TABLE engine_grants (
    tenant_id UUID NOT NULL, account_id UUID NOT NULL, principal_id UUID NOT NULL,
    can_read BOOLEAN NOT NULL, can_modify BOOLEAN NOT NULL, version BIGINT NOT NULL DEFAULT 1,
    PRIMARY KEY(account_id,principal_id), CHECK(NOT can_modify OR can_read),
    FOREIGN KEY(account_id,tenant_id) REFERENCES engine_accounts(id,tenant_id),
    FOREIGN KEY(tenant_id,principal_id) REFERENCES engine_members(tenant_id,principal_id)
);
CREATE TABLE engine_send_as (
    tenant_id UUID NOT NULL, account_id UUID NOT NULL, address_id UUID NOT NULL, principal_id UUID NOT NULL,
    PRIMARY KEY(address_id,principal_id),
    FOREIGN KEY(address_id,account_id,tenant_id) REFERENCES engine_addresses(id,account_id,tenant_id),
    FOREIGN KEY(account_id,principal_id) REFERENCES engine_grants(account_id,principal_id)
);
CREATE TABLE engine_credentials (
    id UUID PRIMARY KEY, tenant_id UUID NOT NULL, principal_id UUID NOT NULL,
    external_key TEXT NOT NULL, label TEXT NOT NULL, protocols JSONB NOT NULL,
    password_hash TEXT NOT NULL, intent_hash TEXT NOT NULL CHECK(intent_hash ~ '^[a-f0-9]{64}$'), active BOOLEAN NOT NULL DEFAULT TRUE, version BIGINT NOT NULL DEFAULT 1,
    UNIQUE(tenant_id,external_key),
    CHECK(jsonb_typeof(protocols)='array' AND jsonb_array_length(protocols)>0
          AND protocols <@ '["imap","smtp","dav"]'::jsonb),
    FOREIGN KEY(tenant_id,principal_id) REFERENCES engine_members(tenant_id,principal_id)
);
CREATE TABLE engine_folders (
    id UUID PRIMARY KEY, account_id UUID NOT NULL REFERENCES engine_accounts(id),
    name TEXT NOT NULL, role TEXT, parent_id UUID,
    uid_validity BIGINT NOT NULL CHECK(uid_validity BETWEEN 1 AND 4294967295),
    next_uid BIGINT NOT NULL DEFAULT 1 CHECK(next_uid BETWEEN 1 AND 4294967295),
    UNIQUE(account_id,name), UNIQUE(id,account_id),
    FOREIGN KEY(parent_id,account_id) REFERENCES engine_folders(id,account_id)
);
CREATE UNIQUE INDEX engine_folder_role ON engine_folders(account_id,role) WHERE role IS NOT NULL;
CREATE TABLE engine_emails (
    id UUID PRIMARY KEY, account_id UUID NOT NULL REFERENCES engine_accounts(id),
    blob_hash TEXT NOT NULL CHECK(blob_hash ~ '^[a-f0-9]{64}$'),
    size BIGINT NOT NULL CHECK(size BETWEEN 0 AND 16777216), received_at TIMESTAMPTZ NOT NULL,
    thread_id UUID NOT NULL, keywords JSONB NOT NULL DEFAULT '{}', parsed JSONB NOT NULL DEFAULT '{}',
    UNIQUE(id,account_id), CHECK(jsonb_typeof(keywords)='object'), CHECK(jsonb_typeof(parsed)='object')
);
CREATE TABLE engine_memberships (
    id UUID PRIMARY KEY, account_id UUID NOT NULL, folder_id UUID NOT NULL, email_id UUID NOT NULL,
    uid BIGINT NOT NULL CHECK(uid BETWEEN 1 AND 4294967295), recent BOOLEAN NOT NULL DEFAULT TRUE,
    UNIQUE(folder_id,uid), UNIQUE(folder_id,email_id),
    FOREIGN KEY(folder_id,account_id) REFERENCES engine_folders(id,account_id),
    FOREIGN KEY(email_id,account_id) REFERENCES engine_emails(id,account_id)
);
CREATE TABLE engine_changes (
    account_id UUID NOT NULL REFERENCES engine_accounts(id), state BIGINT NOT NULL,
    object_type TEXT NOT NULL CHECK(object_type IN ('Email','Mailbox','Thread','Identity')),
    object_id UUID NOT NULL, change_kind TEXT NOT NULL CHECK(change_kind IN ('created','updated','destroyed')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY(account_id,state,object_type,object_id)
);
CREATE INDEX engine_changes_type_state ON engine_changes(account_id,object_type,state);
CREATE TABLE engine_operations (
    id UUID PRIMARY KEY, application TEXT NOT NULL REFERENCES engine_applications(id),
    idempotency_key TEXT NOT NULL CHECK(length(idempotency_key) BETWEEN 1 AND 128),
    fingerprint TEXT NOT NULL CHECK(fingerprint ~ '^[a-f0-9]{64}$'), result JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(), UNIQUE(application,idempotency_key)
);
CREATE TABLE engine_audit (
    id UUID PRIMARY KEY, application TEXT NOT NULL REFERENCES engine_applications(id),
    operation_id UUID REFERENCES engine_operations(id) DEFERRABLE INITIALLY DEFERRED,
    tenant_id UUID REFERENCES engine_tenants(id), actor_subject TEXT NOT NULL,
    action TEXT NOT NULL, resource_id UUID NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
