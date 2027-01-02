CREATE TABLE workflow_graph_runs (
    company_id TEXT NOT NULL CHECK (char_length(company_id) > 0),
    product TEXT NOT NULL CHECK (char_length(product) > 0),
    workflow TEXT NOT NULL CHECK (char_length(workflow) > 0),
    run_key TEXT NOT NULL CHECK (char_length(run_key) BETWEEN 1 AND 200),
    start_node TEXT CHECK (start_node IS NULL OR char_length(start_node) BETWEEN 1 AND 128),
    version BIGINT NOT NULL CHECK (version > 0 AND version <= 9007199254740991),
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'running', 'paused', 'completed', 'failed', 'cancelled')),
    cursor_node TEXT CHECK (cursor_node IS NULL OR char_length(cursor_node) BETWEEN 1 AND 128),
    cursor_seq BIGINT NOT NULL DEFAULT 0 CHECK (cursor_seq >= 0 AND cursor_seq <= 9007199254740991),
    output JSONB NOT NULL DEFAULT '{}'::jsonb CHECK (octet_length(output::TEXT) <= 1048576),
    lease_token TEXT CHECK (lease_token IS NULL OR char_length(lease_token) BETWEEN 1 AND 200),
    lease_fence BIGINT NOT NULL DEFAULT 0 CHECK (lease_fence >= 0 AND lease_fence <= 9007199254740991),
    lease_until BIGINT CHECK (lease_until IS NULL OR lease_until > 0),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    updated_at BIGINT NOT NULL CHECK (updated_at > 0),
    PRIMARY KEY (company_id, product, workflow, run_key),
    FOREIGN KEY (company_id, product, workflow, version)
        REFERENCES workflow_graph_revisions (company_id, product, workflow, version)
        ON DELETE RESTRICT ON UPDATE RESTRICT,
    CHECK (updated_at >= created_at),
    CHECK (cursor_node IS NULL OR cursor_seq > 0),
    CHECK ((lease_token IS NULL AND lease_until IS NULL) OR (lease_token IS NOT NULL AND lease_until IS NOT NULL))
);
CREATE TABLE workflow_graph_run_steps (
    company_id TEXT NOT NULL CHECK (char_length(company_id) > 0),
    product TEXT NOT NULL CHECK (char_length(product) > 0),
    workflow TEXT NOT NULL CHECK (char_length(workflow) > 0),
    run_key TEXT NOT NULL CHECK (char_length(run_key) BETWEEN 1 AND 200),
    seq BIGINT NOT NULL CHECK (seq > 0 AND seq <= 9007199254740991),
    step_key TEXT NOT NULL CHECK (char_length(step_key) BETWEEN 1 AND 200),
    node_id TEXT NOT NULL CHECK (char_length(node_id) BETWEEN 1 AND 128),
    next_node TEXT CHECK (next_node IS NULL OR char_length(next_node) BETWEEN 1 AND 128),
    status TEXT NOT NULL CHECK (status IN ('completed', 'failed', 'skipped')),
    output JSONB NOT NULL DEFAULT '{}'::jsonb CHECK (octet_length(output::TEXT) <= 524288),
    lease_fence BIGINT NOT NULL CHECK (lease_fence >= 1 AND lease_fence <= 9007199254740991),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    PRIMARY KEY (company_id, product, workflow, run_key, seq),
    UNIQUE (company_id, product, workflow, run_key, step_key),
    UNIQUE (company_id, product, workflow, run_key, node_id),
    FOREIGN KEY (company_id, product, workflow, run_key)
        REFERENCES workflow_graph_runs (company_id, product, workflow, run_key)
        ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE INDEX workflow_graph_runs_claim ON workflow_graph_runs (company_id, status, lease_until, updated_at);
CREATE FUNCTION workflow_graph_run_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_RUN_DELETE_FORBIDDEN' USING ERRCODE = '23514';
    END IF;
    IF NEW.company_id IS DISTINCT FROM OLD.company_id
        OR NEW.product IS DISTINCT FROM OLD.product
        OR NEW.workflow IS DISTINCT FROM OLD.workflow
        OR NEW.run_key IS DISTINCT FROM OLD.run_key
        OR NEW.start_node IS DISTINCT FROM OLD.start_node
        OR NEW.version IS DISTINCT FROM OLD.version
        OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_RUN_IMMUTABLE' USING ERRCODE = '23514';
    END IF;
    IF OLD.status IN ('completed', 'failed', 'cancelled') THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_RUN_TERMINAL' USING ERRCODE = '23514';
    END IF;
    IF NEW.lease_fence < OLD.lease_fence
        OR NEW.cursor_seq < OLD.cursor_seq
        OR (NEW.cursor_seq = OLD.cursor_seq AND NEW.cursor_node IS DISTINCT FROM OLD.cursor_node)
        OR (NEW.cursor_seq = OLD.cursor_seq AND NEW.output IS DISTINCT FROM OLD.output)
        OR NEW.updated_at < OLD.updated_at THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_RUN_CAS_INVALID' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER workflow_graph_run_guard BEFORE UPDATE OR DELETE ON workflow_graph_runs
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_run_guard();
CREATE FUNCTION workflow_graph_run_step_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'WORKFLOW_GRAPH_RUN_STEP_IMMUTABLE' USING ERRCODE = '23514';
END $$;
CREATE TRIGGER workflow_graph_run_step_immutable BEFORE UPDATE OR DELETE ON workflow_graph_run_steps
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_run_step_immutable();
CREATE FUNCTION workflow_graph_run_step_fence() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE current_fence BIGINT;
BEGIN
    SELECT lease_fence INTO current_fence FROM workflow_graph_runs
        WHERE company_id = NEW.company_id AND product = NEW.product
        AND workflow = NEW.workflow AND run_key = NEW.run_key FOR UPDATE;
    IF FOUND AND current_fence <> NEW.lease_fence THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_RUN_STEP_STALE_FENCE' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER workflow_graph_run_step_fence BEFORE INSERT ON workflow_graph_run_steps
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_run_step_fence();
DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); BEGIN
    IF right(current_user, 10) = '_migration' AND EXISTS (SELECT 1 FROM pg_roles WHERE rolname = app_role) THEN
        EXECUTE format('GRANT SELECT, INSERT, UPDATE ON workflow_graph_runs TO %I', app_role);
        EXECUTE format('GRANT SELECT, INSERT ON workflow_graph_run_steps TO %I', app_role);
    END IF;
END; $$;
