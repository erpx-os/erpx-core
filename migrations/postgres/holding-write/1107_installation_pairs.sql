CREATE TABLE installation_pairs (
    id TEXT PRIMARY KEY,
    holding_id TEXT NOT NULL,
    company_id TEXT NOT NULL,
    initiator_company_id TEXT NOT NULL,
    peer_company_id TEXT NOT NULL,
    initiator_installation_id TEXT NOT NULL,
    peer_installation_id TEXT NOT NULL,
    peer_fingerprint TEXT NOT NULL CHECK (peer_fingerprint ~ '^[0-9a-f]{64}$'),
    agreement_ref TEXT NOT NULL CHECK (agreement_ref <> ''),
    grant_revision TEXT NOT NULL CHECK (grant_revision ~ '^[0-9a-f]{64}$'),
    state TEXT NOT NULL DEFAULT 'proposed' CHECK (state IN ('proposed', 'active', 'suspended', 'revoked', 'detached')),
    version BIGINT NOT NULL DEFAULT 1 CHECK (version > 0),
    initiator_person_id TEXT NOT NULL,
    initiator_user_id TEXT NOT NULL,
    peer_approver_person_id TEXT,
    peer_approver_user_id TEXT,
    proposed_at BIGINT NOT NULL CHECK (proposed_at > 0),
    effective_at BIGINT,
    expires_at BIGINT CHECK (expires_at IS NULL OR expires_at > proposed_at),
    decided_at BIGINT,
    terminal_at BIGINT,
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL,
    CHECK (initiator_installation_id <> peer_installation_id),
    CHECK (initiator_company_id = company_id AND peer_company_id = company_id),
    CHECK ((state IN ('revoked', 'detached')) = (terminal_at IS NOT NULL)),
    CHECK (state NOT IN ('active', 'suspended') OR decided_at IS NOT NULL),
    CHECK (decided_at IS NULL OR peer_approver_person_id IS NOT NULL),
    CHECK (peer_approver_person_id IS NULL OR peer_approver_person_id <> initiator_person_id),
    CHECK (peer_approver_user_id IS NULL OR peer_approver_user_id <> initiator_user_id)
);
CREATE UNIQUE INDEX installation_pairs_open_pair
    ON installation_pairs (
        LEAST(initiator_installation_id, peer_installation_id),
        GREATEST(initiator_installation_id, peer_installation_id)
    )
    WHERE state IN ('proposed', 'active', 'suspended');
CREATE INDEX installation_pairs_company
    ON installation_pairs (holding_id, company_id, state, expires_at);
CREATE INDEX installation_pairs_peer
    ON installation_pairs (peer_installation_id, state);
CREATE FUNCTION installation_pair_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'INSTALLATION_PAIR_IMMUTABLE' USING ERRCODE = '23514';
    END IF;
    IF OLD.holding_id IS DISTINCT FROM NEW.holding_id
        OR OLD.company_id IS DISTINCT FROM NEW.company_id
        OR OLD.initiator_company_id IS DISTINCT FROM NEW.initiator_company_id
        OR OLD.peer_company_id IS DISTINCT FROM NEW.peer_company_id
        OR OLD.initiator_installation_id IS DISTINCT FROM NEW.initiator_installation_id
        OR OLD.peer_installation_id IS DISTINCT FROM NEW.peer_installation_id
        OR OLD.initiator_person_id IS DISTINCT FROM NEW.initiator_person_id
        OR OLD.initiator_user_id IS DISTINCT FROM NEW.initiator_user_id
        OR OLD.proposed_at IS DISTINCT FROM NEW.proposed_at
        OR OLD.created_at IS DISTINCT FROM NEW.created_at THEN
        RAISE EXCEPTION 'INSTALLATION_PAIR_IDENTITY_IMMUTABLE' USING ERRCODE = '23514';
    END IF;
    IF OLD.state IN ('revoked', 'detached') AND NEW.state IS DISTINCT FROM OLD.state THEN
        RAISE EXCEPTION 'INSTALLATION_PAIR_TERMINAL' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER installation_pair_guard
    BEFORE UPDATE OR DELETE ON installation_pairs
    FOR EACH ROW EXECUTE FUNCTION installation_pair_guard();
CREATE TABLE installation_pair_field_sharing (
    pair_id TEXT NOT NULL REFERENCES installation_pairs(id),
    app_id TEXT NOT NULL CHECK (app_id <> ''),
    module_id TEXT NOT NULL DEFAULT '',
    record_type TEXT NOT NULL CHECK (record_type <> ''),
    field_id TEXT NOT NULL CHECK (field_id <> ''),
    sharing TEXT NOT NULL CHECK (sharing IN ('shareable', 'shareable_masked', 'not_shareable')),
    purpose TEXT NOT NULL DEFAULT '',
    approver_person_id TEXT NOT NULL,
    effective_at BIGINT NOT NULL CHECK (effective_at > 0),
    grant_revision TEXT NOT NULL CHECK (grant_revision ~ '^[0-9a-f]{64}$'),
    version BIGINT NOT NULL DEFAULT 1 CHECK (version > 0),
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL,
    PRIMARY KEY (pair_id, app_id, module_id, record_type, field_id),
    CHECK (sharing = 'not_shareable' OR purpose <> '')
);
