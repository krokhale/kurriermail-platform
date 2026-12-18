ALTER TABLE engine_audit ADD COLUMN actor_principal_id UUID REFERENCES engine_principals(id);
ALTER TABLE engine_folders DROP CONSTRAINT engine_folders_account_id_name_key;
ALTER TABLE engine_folders ADD CONSTRAINT engine_folder_sibling_name UNIQUE NULLS NOT DISTINCT(account_id,parent_id,name);
