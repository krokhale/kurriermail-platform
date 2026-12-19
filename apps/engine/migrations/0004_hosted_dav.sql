CREATE TABLE engine_dav_collections (
    id UUID PRIMARY KEY, tenant_id UUID NOT NULL REFERENCES engine_tenants(id),
    kind TEXT NOT NULL CHECK(kind IN ('calendar','addressbook')),
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 256), time_zone TEXT,
    creator_id UUID NOT NULL, version BIGINT NOT NULL DEFAULT 1,
    change_state BIGINT NOT NULL DEFAULT 0, UNIQUE(id,tenant_id),
    CHECK((kind='calendar' AND time_zone IS NOT NULL) OR (kind='addressbook' AND time_zone IS NULL)),
    FOREIGN KEY(tenant_id,creator_id) REFERENCES engine_members(tenant_id,principal_id)
);
CREATE TABLE engine_dav_grants (
    collection_id UUID NOT NULL, tenant_id UUID NOT NULL, principal_id UUID NOT NULL,
    can_read BOOLEAN NOT NULL, can_modify BOOLEAN NOT NULL,
    version BIGINT NOT NULL DEFAULT 1, PRIMARY KEY(collection_id,principal_id),
    CHECK(NOT can_modify OR can_read),
    FOREIGN KEY(collection_id,tenant_id) REFERENCES engine_dav_collections(id,tenant_id),
    FOREIGN KEY(tenant_id,principal_id) REFERENCES engine_members(tenant_id,principal_id)
);
CREATE TABLE engine_dav_objects (
    id UUID NOT NULL, collection_id UUID NOT NULL REFERENCES engine_dav_collections(id),
    name TEXT NOT NULL, uid TEXT NOT NULL CHECK(length(uid) BETWEEN 1 AND 1024),
    blob_hash TEXT NOT NULL CHECK(blob_hash ~ '^[a-f0-9]{64}$'),
    etag UUID NOT NULL, summary JSONB NOT NULL CHECK(jsonb_typeof(summary)='object'),
    deleted BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY(collection_id,id), UNIQUE(collection_id,name), UNIQUE(collection_id,uid)
);
CREATE TABLE engine_dav_changes (
    collection_id UUID NOT NULL REFERENCES engine_dav_collections(id),
    state BIGINT NOT NULL, object_id UUID NOT NULL, etag UUID,
    deleted BOOLEAN NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY(collection_id,state), CHECK(deleted OR etag IS NOT NULL)
);
CREATE INDEX engine_dav_grants_member ON engine_dav_grants(tenant_id,principal_id);
