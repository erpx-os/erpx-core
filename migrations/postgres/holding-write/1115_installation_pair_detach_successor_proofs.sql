CREATE TABLE installation_pair_detach_successor_proofs (
    pair_id TEXT PRIMARY KEY REFERENCES installation_pairs(id),
    pair_version BIGINT NOT NULL CHECK (pair_version > 0),
    agreement_ref TEXT NOT NULL CHECK (agreement_ref ~ '^[^[:space:][:cntrl:]]+$' AND char_length(agreement_ref) <= 200),
    grant_revision TEXT NOT NULL CHECK (grant_revision ~ '^[0-9a-f]{64}$'),
    branch_approver_person_id TEXT NOT NULL CHECK (branch_approver_person_id ~ '^[^[:space:][:cntrl:]]+$' AND char_length(branch_approver_person_id) <= 200),
    branch_approver_user_id TEXT NOT NULL CHECK (branch_approver_user_id <> '' AND char_length(branch_approver_user_id) <= 200 AND branch_approver_user_id !~ '[[:cntrl:]]'),
    centre_approver_person_id TEXT NOT NULL CHECK (centre_approver_person_id ~ '^[^[:space:][:cntrl:]]+$' AND char_length(centre_approver_person_id) <= 200),
    centre_approver_user_id TEXT NOT NULL CHECK (centre_approver_user_id <> '' AND char_length(centre_approver_user_id) <= 200 AND centre_approver_user_id !~ '[[:cntrl:]]'),
    replacement_sign_in_approved BOOLEAN NOT NULL CHECK (replacement_sign_in_approved),
    verified_at BIGINT NOT NULL CHECK (verified_at > 0),
    manifest_ref TEXT NOT NULL CHECK (manifest_ref ~ '^[^[:space:][:cntrl:]]+$' AND char_length(manifest_ref) <= 200),
    rollback_plan_ref TEXT NOT NULL CHECK (rollback_plan_ref ~ '^[^[:space:][:cntrl:]]+$' AND char_length(rollback_plan_ref) <= 200),
    version BIGINT NOT NULL DEFAULT 1 CHECK (version > 0),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    updated_at BIGINT NOT NULL CHECK (updated_at > 0),
    CHECK (branch_approver_person_id <> centre_approver_person_id),
    CHECK (branch_approver_user_id <> centre_approver_user_id),
    CHECK (manifest_ref <> rollback_plan_ref),
    CHECK (updated_at >= created_at)
);
CREATE FUNCTION installation_pair_detach_successor_proof_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    pair installation_pairs%ROWTYPE;
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'INSTALLATION_PAIR_DETACH_SUCCESSOR_PROOF_IMMUTABLE' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'UPDATE' THEN
        IF NEW.pair_id IS DISTINCT FROM OLD.pair_id
            OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
            RAISE EXCEPTION 'INSTALLATION_PAIR_DETACH_SUCCESSOR_PROOF_IMMUTABLE' USING ERRCODE = '23514';
        END IF;
        IF NEW.version <= OLD.version OR NEW.updated_at < OLD.updated_at THEN
            RAISE EXCEPTION 'INSTALLATION_PAIR_DETACH_SUCCESSOR_PROOF_VERSION' USING ERRCODE = '23514';
        END IF;
    END IF;
    SELECT * INTO pair FROM installation_pairs WHERE id = NEW.pair_id FOR SHARE;
    IF NOT FOUND
        OR NEW.pair_version IS DISTINCT FROM pair.version
        OR NEW.agreement_ref IS DISTINCT FROM pair.agreement_ref
        OR NEW.grant_revision IS DISTINCT FROM pair.grant_revision
        OR NEW.verified_at < pair.proposed_at
        OR NEW.branch_approver_person_id = pair.initiator_person_id
        OR NEW.centre_approver_person_id = pair.initiator_person_id
        OR NEW.branch_approver_user_id = pair.initiator_user_id
        OR NEW.centre_approver_user_id = pair.initiator_user_id THEN
        RAISE EXCEPTION 'INSTALLATION_PAIR_DETACH_SUCCESSOR_PROOF_INELIGIBLE' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER installation_pair_detach_successor_proof_guard
    BEFORE INSERT OR UPDATE OR DELETE ON installation_pair_detach_successor_proofs
    FOR EACH ROW EXECUTE FUNCTION installation_pair_detach_successor_proof_guard();
