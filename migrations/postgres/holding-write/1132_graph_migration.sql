CREATE TABLE workflow_graph_migrations (
    company_id TEXT NOT NULL CHECK (char_length(company_id) > 0),
    product TEXT NOT NULL CHECK (char_length(product) > 0),
    workflow TEXT NOT NULL CHECK (char_length(workflow) > 0),
    run_key TEXT NOT NULL CHECK (char_length(run_key) BETWEEN 1 AND 200),
    migration_key TEXT NOT NULL CHECK (char_length(migration_key) BETWEEN 1 AND 128),
    from_version BIGINT NOT NULL CHECK (from_version > 0 AND from_version <= 9007199254740991),
    to_version BIGINT NOT NULL CHECK (to_version > 0 AND to_version <= 9007199254740991),
    from_schema_version BIGINT NOT NULL CHECK (from_schema_version = 1),
    to_schema_version BIGINT NOT NULL CHECK (to_schema_version = 1),
    base_revision BIGINT NOT NULL CHECK (base_revision >= 0 AND base_revision <= 9007199254740991),
    plan JSONB NOT NULL CHECK (COALESCE(
        jsonb_typeof(plan) = 'object'
        AND octet_length(plan::TEXT) <= 524288,
        FALSE)),
    migrated_output JSONB NOT NULL CHECK (COALESCE(
        jsonb_typeof(migrated_output) = 'object'
        AND octet_length(migrated_output::TEXT) <= 1048576,
        FALSE)),
    created_by TEXT NOT NULL CHECK (char_length(created_by) > 0),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    PRIMARY KEY (company_id, product, workflow, run_key, migration_key),
    FOREIGN KEY (company_id, product, workflow, run_key)
        REFERENCES workflow_graph_runs (company_id, product, workflow, run_key)
        ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (company_id, product, workflow, from_version)
        REFERENCES workflow_graph_revisions (company_id, product, workflow, version)
        ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (company_id, product, workflow, to_version)
        REFERENCES workflow_graph_revisions (company_id, product, workflow, version)
        ON DELETE RESTRICT ON UPDATE RESTRICT,
    UNIQUE (company_id, product, workflow, run_key, from_version),
    UNIQUE (company_id, product, workflow, run_key, to_version),
    CHECK (to_version > from_version)
);
CREATE FUNCTION workflow_graph_migration_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'WORKFLOW_GRAPH_MIGRATION_IMMUTABLE' USING ERRCODE = '23514';
END $$;
CREATE TRIGGER workflow_graph_migration_immutable BEFORE UPDATE OR DELETE ON workflow_graph_migrations
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_migration_immutable();
CREATE FUNCTION workflow_graph_run_successor_claim_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE head_version BIGINT;
BEGIN
    IF TG_OP = 'UPDATE'
        AND NEW.lease_token IS NOT NULL
        AND (OLD.lease_token IS DISTINCT FROM NEW.lease_token
            OR OLD.lease_until IS DISTINCT FROM NEW.lease_until) THEN
        SELECT max(to_version) INTO head_version
            FROM workflow_graph_migrations
            WHERE company_id = NEW.company_id AND product = NEW.product
                AND workflow = NEW.workflow AND run_key = NEW.run_key;
        IF head_version IS NOT NULL
            AND COALESCE((NEW.output -> 'pin' ->> 'graphRevision')::BIGINT, -1) <> head_version THEN
            RAISE EXCEPTION 'WORKFLOW_GRAPH_RUN_STALE_VERSION_CLAIM' USING ERRCODE = '23514';
        END IF;
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER workflow_graph_run_successor_claim_guard BEFORE UPDATE ON workflow_graph_runs
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_run_successor_claim_guard();
DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); BEGIN
    IF right(current_user, 10) = '_migration' AND EXISTS (SELECT 1 FROM pg_roles WHERE rolname = app_role) THEN
        EXECUTE format('GRANT SELECT, INSERT ON workflow_graph_migrations TO %I', app_role);
    END IF;
END; $$;
