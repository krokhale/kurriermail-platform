ALTER TABLE engine_operations ADD COLUMN actor_id uuid REFERENCES users(id);
