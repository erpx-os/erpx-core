CREATE TABLE workflow_graph_joins (
    company_id TEXT NOT NULL CHECK (char_length(company_id) > 0),
    product TEXT NOT NULL CHECK (char_length(product) > 0),
    workflow TEXT NOT NULL CHECK (char_length(workflow) > 0),
    run_key TEXT NOT NULL CHECK (char_length(run_key) BETWEEN 1 AND 200),
    node_id TEXT NOT NULL CHECK (char_length(node_id) BETWEEN 1 AND 128),
    iteration BIGINT NOT NULL CHECK (iteration >= 0 AND iteration <= 9007199254740991),
    state JSONB NOT NULL CHECK (COALESCE(
        jsonb_typeof(state) = 'object'
        AND octet_length(state::TEXT) <= 524288,
        FALSE)),
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'joined')),
    revision BIGINT NOT NULL DEFAULT 0 CHECK (revision >= 0 AND revision <= 9007199254740991),
    version BIGINT NOT NULL DEFAULT 1 CHECK (version >= 1 AND version <= 9007199254740991),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    updated_at BIGINT NOT NULL CHECK (updated_at > 0),
    joined_at BIGINT CHECK (joined_at IS NULL OR joined_at > 0),
    PRIMARY KEY (company_id, product, workflow, run_key, node_id, iteration),
    FOREIGN KEY (company_id, product, workflow, run_key)
        REFERENCES workflow_graph_runs (company_id, product, workflow, run_key)
        ON DELETE RESTRICT ON UPDATE RESTRICT,
    CHECK (updated_at >= created_at),
    CHECK (version = revision + 1),
    CHECK ((status = 'joined') = (joined_at IS NOT NULL)),
    CHECK (joined_at IS NULL OR joined_at >= created_at)
);
CREATE INDEX workflow_graph_joins_run ON workflow_graph_joins (company_id, product, workflow, run_key, status);
CREATE FUNCTION workflow_graph_join_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_JOIN_DELETE_FORBIDDEN' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'INSERT' THEN
        IF NEW.status <> 'pending' OR NEW.revision <> 0 OR NEW.version <> 1
            OR NEW.joined_at IS NOT NULL OR NEW.updated_at < NEW.created_at THEN
            RAISE EXCEPTION 'WORKFLOW_GRAPH_JOIN_INSERT_INVALID' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF OLD.status = 'joined' THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_JOIN_TERMINAL_IMMUTABLE' USING ERRCODE = '23514';
    END IF;
    IF NEW.company_id IS DISTINCT FROM OLD.company_id
        OR NEW.product IS DISTINCT FROM OLD.product
        OR NEW.workflow IS DISTINCT FROM OLD.workflow
        OR NEW.run_key IS DISTINCT FROM OLD.run_key
        OR NEW.node_id IS DISTINCT FROM OLD.node_id
        OR NEW.iteration IS DISTINCT FROM OLD.iteration
        OR NEW.created_at IS DISTINCT FROM OLD.created_at
        OR NEW.version <> OLD.version + 1
        OR NEW.revision <> OLD.revision + 1
        OR NEW.updated_at < OLD.updated_at
        OR (NEW.status = 'joined' AND NEW.joined_at IS NULL)
        OR (NEW.status = 'pending' AND NEW.joined_at IS NOT NULL) THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_JOIN_CAS_INVALID' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER workflow_graph_join_guard BEFORE INSERT OR UPDATE OR DELETE ON workflow_graph_joins
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_join_guard();
DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); BEGIN
    IF right(current_user, 10) = '_migration' AND EXISTS (SELECT 1 FROM pg_roles WHERE rolname = app_role) THEN
        EXECUTE format('GRANT SELECT, INSERT, UPDATE ON workflow_graph_joins TO %I', app_role);
    END IF;
END; $$;
