CREATE TYPE workspace_role AS ENUM ('owner', 'admin', 'member');
CREATE TYPE subscription_state AS ENUM ('pending', 'active', 'suspended');
CREATE TYPE invitation_state AS ENUM ('pending', 'accepted', 'revoked');
CREATE TYPE operation_state AS ENUM ('pending', 'succeeded', 'failed');
CREATE TABLE users (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(), auth_issuer text NOT NULL,
  auth_subject text NOT NULL, email text NOT NULL, name text NOT NULL,
  engine_principal_id uuid, created_at timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT users_auth_identity_unique UNIQUE (auth_issuer, auth_subject)
);
CREATE TABLE web_sessions (
  token_hash text PRIMARY KEY, user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
  expires_at timestamptz NOT NULL, created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE workspaces (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(), name text NOT NULL,
  subscription subscription_state NOT NULL DEFAULT 'pending', engine_tenant_id uuid,
  created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE workspace_members (
  workspace_id uuid NOT NULL REFERENCES workspaces ON DELETE CASCADE,
  user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
  role workspace_role NOT NULL DEFAULT 'member', active boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT now(), PRIMARY KEY (workspace_id, user_id)
);
CREATE INDEX workspace_members_user_idx ON workspace_members(user_id);
CREATE TABLE workspace_invitations (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(), workspace_id uuid NOT NULL REFERENCES workspaces ON DELETE CASCADE,
  email text NOT NULL, role workspace_role NOT NULL, token_hash text NOT NULL UNIQUE,
  invited_by uuid NOT NULL REFERENCES users, status invitation_state NOT NULL DEFAULT 'pending',
  expires_at timestamptz NOT NULL, created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE engine_operations (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(), workspace_id uuid NOT NULL REFERENCES workspaces ON DELETE CASCADE,
  intent jsonb NOT NULL, status operation_state NOT NULL DEFAULT 'pending',
  attempts integer NOT NULL DEFAULT 0, next_attempt_at timestamptz NOT NULL DEFAULT now(),
  last_code text, created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX engine_operations_pending_idx ON engine_operations(status, next_attempt_at);
