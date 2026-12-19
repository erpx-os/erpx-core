ALTER TABLE installation_pair_commands
    ADD COLUMN target JSONB CHECK (target IS NULL OR jsonb_typeof(target) = 'object');
