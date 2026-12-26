ALTER TABLE ai_connection_revisions DROP CONSTRAINT ai_connection_revisions_provider_preset_check;
ALTER TABLE ai_connection_revisions ADD CONSTRAINT ai_connection_revisions_provider_preset_check CHECK (provider_preset IN ('custom','opencode-zen','opencode-go','local'));
