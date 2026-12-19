CREATE TABLE installation_pair_command_callers (
    command_id TEXT PRIMARY KEY REFERENCES installation_pair_commands(command_id) DEFERRABLE INITIALLY DEFERRED,
    pair_id TEXT NOT NULL REFERENCES installation_pairs(id),
    company_id TEXT NOT NULL CHECK (company_id <> ''),
    holding_id TEXT NOT NULL CHECK (holding_id <> ''),
    branch_id TEXT NOT NULL CHECK (branch_id <> ''),
    user_id TEXT NOT NULL CHECK (user_id <> ''),
    submitted_at BIGINT NOT NULL CHECK (submitted_at > 0)
);
CREATE INDEX installation_pair_command_callers_pair_submitted
    ON installation_pair_command_callers (pair_id, submitted_at);
