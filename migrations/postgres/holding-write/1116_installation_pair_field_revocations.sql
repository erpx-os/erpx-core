CREATE TABLE installation_pair_field_revocations (
    pair_id TEXT NOT NULL REFERENCES installation_pairs(id),
    scope TEXT NOT NULL CHECK (scope IN ('pair', 'app', 'field')),
    app_id TEXT NOT NULL DEFAULT '' CHECK (char_length(app_id) <= 200 AND app_id !~ '[[:space:][:cntrl:]]'),
    module_id TEXT NOT NULL DEFAULT '' CHECK (char_length(module_id) <= 200 AND module_id !~ '[[:cntrl:]]'),
    record_type TEXT NOT NULL DEFAULT '' CHECK (char_length(record_type) <= 200 AND record_type !~ '[[:space:][:cntrl:]]'),
    field_id TEXT NOT NULL DEFAULT '' CHECK (char_length(field_id) <= 200 AND field_id !~ '[[:space:][:cntrl:]]'),
    grant_revision TEXT NOT NULL CHECK (grant_revision ~ '^[0-9a-f]{64}$'),
    field_version BIGINT NOT NULL DEFAULT 0,
    revoked_at BIGINT NOT NULL CHECK (revoked_at > 0),
    approver_person_id TEXT NOT NULL CHECK (approver_person_id ~ '^[^[:space:][:cntrl:]]+$' AND char_length(approver_person_id) <= 200),
    reason TEXT NOT NULL CHECK (reason ~ '^[^[:space:][:cntrl:]]+$' AND char_length(reason) <= 200),
    retention TEXT NOT NULL CHECK (retention IN ('retain', 'revoke_central_copy', 'take_to_branch')),
    evidence_under_hold BOOLEAN NOT NULL,
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    updated_at BIGINT NOT NULL CHECK (updated_at > 0),
    PRIMARY KEY (pair_id, scope, app_id, module_id, record_type, field_id, field_version),
    CHECK (updated_at >= created_at),
    CHECK (
        (scope = 'pair' AND app_id = '' AND module_id = '' AND record_type = '' AND field_id = '' AND field_version = 0)
        OR (scope = 'app' AND app_id <> '' AND module_id = '' AND record_type = '' AND field_id = '' AND field_version > 0)
        OR (scope = 'field' AND app_id <> '' AND record_type <> '' AND field_id <> '' AND field_version > 0)
    )
);
CREATE INDEX installation_pair_field_revocations_pair_revoked
    ON installation_pair_field_revocations (pair_id, revoked_at);
CREATE FUNCTION installation_pair_field_revocation_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'INSTALLATION_PAIR_FIELD_REVOCATION_IMMUTABLE' USING ERRCODE = '23514';
END $$;
CREATE TRIGGER installation_pair_field_revocation_guard
    BEFORE UPDATE OR DELETE ON installation_pair_field_revocations
    FOR EACH ROW EXECUTE FUNCTION installation_pair_field_revocation_guard();
