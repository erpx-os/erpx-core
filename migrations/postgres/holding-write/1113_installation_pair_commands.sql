CREATE TABLE installation_pair_commands (
    command_id TEXT PRIMARY KEY CHECK (command_id <> '' AND char_length(command_id) <= 200),
    pair_id TEXT NOT NULL REFERENCES installation_pairs(id),
    company_id TEXT NOT NULL CHECK (company_id <> ''),
    package_id TEXT NOT NULL CHECK (package_id <> ''),
    kind TEXT NOT NULL CHECK (kind <> ''),
    purpose TEXT NOT NULL CHECK (purpose <> ''),
    payload_hash CHAR(64) NOT NULL CHECK (payload_hash ~ '^[0-9a-f]{64}$'),
    grant_revision CHAR(64) NOT NULL CHECK (grant_revision ~ '^[0-9a-f]{64}$'),
    prepared_at BIGINT NOT NULL CHECK (prepared_at > 0),
    sent_at BIGINT CHECK (sent_at IS NULL OR sent_at > 0),
    fields JSONB NOT NULL CHECK (jsonb_typeof(fields) = 'array' AND jsonb_array_length(fields) BETWEEN 1 AND 100)
);
CREATE INDEX installation_pair_commands_pair_prepared
    ON installation_pair_commands (pair_id, prepared_at);
CREATE TABLE installation_pair_command_receipts (
    command_id TEXT PRIMARY KEY REFERENCES installation_pair_commands(command_id),
    pair_id TEXT NOT NULL CHECK (pair_id <> ''),
    package_id TEXT NOT NULL CHECK (package_id <> ''),
    kind TEXT NOT NULL CHECK (kind <> ''),
    payload_hash CHAR(64) NOT NULL CHECK (payload_hash ~ '^[0-9a-f]{64}$'),
    outcome TEXT NOT NULL CHECK (outcome IN ('confirmed', 'denied', 'partial', 'conflicted')),
    reason TEXT CHECK (reason IS NULL OR reason <> ''),
    recorded_at BIGINT NOT NULL CHECK (recorded_at > 0),
    checked_at BIGINT NOT NULL CHECK (checked_at >= recorded_at)
);
CREATE INDEX installation_pair_command_receipts_pair
    ON installation_pair_command_receipts (pair_id, recorded_at);
