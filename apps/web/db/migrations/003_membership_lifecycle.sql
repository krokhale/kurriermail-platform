ALTER TYPE operation_state ADD VALUE IF NOT EXISTS 'superseded';
ALTER TABLE workspace_members ADD COLUMN generation integer NOT NULL DEFAULT 0 CHECK (generation >= 0);
ALTER TABLE workspace_members ADD COLUMN engine_generation integer;
ALTER TABLE engine_operations ADD COLUMN member_generation integer NOT NULL DEFAULT 0 CHECK (member_generation >= 0);
ALTER TABLE engine_operations ADD COLUMN sequence bigint GENERATED ALWAYS AS IDENTITY;
CREATE UNIQUE INDEX engine_operations_sequence_unique ON engine_operations(sequence);
CREATE INDEX engine_operations_workspace_sequence_idx ON engine_operations(workspace_id, sequence);

-- Preserve known pending removals from the foundation representation. Historical
-- completed operations remain unchanged. Existing active pending rejoin history
-- requires an operator audit before a production upgrade; this initial dev store
-- has no such pending operations and no production migration is authorized.
UPDATE workspace_members SET generation=1 WHERE NOT active;
UPDATE engine_operations o SET intent=jsonb_set(o.intent,'{kind}','"member.remove"'), member_generation=m.generation
FROM workspace_members m WHERE o.workspace_id=m.workspace_id AND o.intent->>'userId'=m.user_id::text
AND o.intent->>'kind'='member.sync' AND o.status IN ('pending','failed') AND NOT m.active;
UPDATE workspace_members m SET engine_generation=m.generation
FROM workspaces w WHERE w.id=m.workspace_id AND m.active AND w.engine_tenant_id IS NOT NULL
AND NOT EXISTS (SELECT 1 FROM engine_operations o WHERE o.workspace_id=m.workspace_id
AND o.intent->>'userId'=m.user_id::text AND o.status IN ('pending','failed'));
