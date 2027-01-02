ALTER TABLE installation_pair_field_sharing
    ADD COLUMN field_class TEXT CHECK (field_class IN ('normal', 'core', 'private')),
    ADD COLUMN fresh_until BIGINT CHECK (fresh_until IS NULL OR fresh_until > 0);
CREATE TABLE installation_pair_app_grants (
    pair_id TEXT NOT NULL REFERENCES installation_pairs(id),
    package_id TEXT NOT NULL CHECK (package_id <> ''),
    directions TEXT[] NOT NULL CHECK (cardinality(directions) >= 1 AND directions <@ ARRAY['send', 'receive_report', 'transact']::TEXT[]),
    permission_ids TEXT[] NOT NULL DEFAULT '{}',
    grant_revision TEXT NOT NULL CHECK (grant_revision ~ '^[0-9a-f]{64}$'),
    state TEXT NOT NULL DEFAULT 'active' CHECK (state IN ('active', 'revoked')),
    version BIGINT NOT NULL DEFAULT 1 CHECK (version > 0),
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL,
    PRIMARY KEY (pair_id, package_id)
);
CREATE INDEX installation_pair_app_grants_pair
    ON installation_pair_app_grants (pair_id, state);
CREATE TABLE installation_pair_app_grant_batches (
    idempotency_key TEXT PRIMARY KEY CHECK (char_length(idempotency_key) BETWEEN 16 AND 128 AND idempotency_key ~ '^[A-Za-z0-9_-]+$'),
    digest TEXT NOT NULL CHECK (digest ~ '^[0-9a-f]{64}$'),
    pair_id TEXT NOT NULL REFERENCES installation_pairs(id),
    revision TEXT NOT NULL CHECK (revision ~ '^[0-9a-f]{64}$'),
    grants JSONB NOT NULL,
    created_at BIGINT NOT NULL
);
