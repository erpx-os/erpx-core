CREATE TABLE workflow_graph_timers (
    company_id TEXT NOT NULL CHECK (char_length(company_id) > 0),
    product TEXT NOT NULL CHECK (char_length(product) > 0),
    workflow TEXT NOT NULL CHECK (char_length(workflow) > 0),
    run_key TEXT NOT NULL CHECK (char_length(run_key) BETWEEN 1 AND 200),
    timer_key TEXT NOT NULL CHECK (char_length(timer_key) BETWEEN 1 AND 200),
    node_id TEXT NOT NULL CHECK (char_length(node_id) BETWEEN 1 AND 128),
    due_at BIGINT NOT NULL CHECK (due_at > 0 AND due_at <= 9007199254740991),
    payload JSONB NOT NULL DEFAULT '{}'::jsonb CHECK (octet_length(payload::TEXT) <= 524288),
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'claimed', 'fired', 'cancelled')),
    claim_token TEXT CHECK (claim_token IS NULL OR char_length(claim_token) BETWEEN 1 AND 200),
    claim_fence BIGINT NOT NULL DEFAULT 0 CHECK (claim_fence >= 0 AND claim_fence <= 9007199254740991),
    claim_until BIGINT CHECK (claim_until IS NULL OR claim_until > 0),
    claim_count BIGINT NOT NULL DEFAULT 0 CHECK (claim_count >= 0 AND claim_count <= 9007199254740991),
    version BIGINT NOT NULL DEFAULT 1 CHECK (version > 0 AND version <= 9007199254740991),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    updated_at BIGINT NOT NULL CHECK (updated_at > 0),
    fired_at BIGINT CHECK (fired_at IS NULL OR fired_at > 0),
    cancelled_at BIGINT CHECK (cancelled_at IS NULL OR cancelled_at > 0),
    PRIMARY KEY (company_id, product, workflow, run_key, timer_key),
    FOREIGN KEY (company_id, product, workflow, run_key)
        REFERENCES workflow_graph_runs (company_id, product, workflow, run_key)
        ON DELETE RESTRICT ON UPDATE RESTRICT,
    CHECK (updated_at >= created_at),
    CHECK (claim_count <= claim_fence),
    CHECK ((status = 'pending' AND claim_token IS NULL AND claim_until IS NULL)
        OR (status = 'claimed' AND claim_token IS NOT NULL AND claim_until IS NOT NULL)
        OR (status = 'fired' AND claim_token IS NOT NULL AND claim_until IS NULL AND fired_at IS NOT NULL)
        OR (status = 'cancelled' AND claim_until IS NULL AND cancelled_at IS NOT NULL)),
    CHECK ((status = 'fired') = (fired_at IS NOT NULL)),
    CHECK ((status = 'cancelled') = (cancelled_at IS NOT NULL)),
    CHECK (fired_at IS NULL OR fired_at >= created_at),
    CHECK (cancelled_at IS NULL OR cancelled_at >= created_at)
);
CREATE INDEX workflow_graph_timers_due ON workflow_graph_timers (status, due_at, claim_until);
CREATE FUNCTION workflow_graph_timer_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_TIMER_DELETE_FORBIDDEN' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'INSERT' THEN
        IF NEW.status <> 'pending' OR NEW.claim_token IS NOT NULL OR NEW.claim_until IS NOT NULL
            OR NEW.claim_fence <> 0 OR NEW.claim_count <> 0 OR NEW.version <> 1
            OR NEW.fired_at IS NOT NULL OR NEW.cancelled_at IS NOT NULL
            OR NEW.updated_at < NEW.created_at THEN
            RAISE EXCEPTION 'WORKFLOW_GRAPH_TIMER_INSERT_INVALID' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF OLD.status IN ('fired', 'cancelled') THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_TIMER_TERMINAL_IMMUTABLE' USING ERRCODE = '23514';
    END IF;
    IF NEW.company_id IS DISTINCT FROM OLD.company_id
        OR NEW.product IS DISTINCT FROM OLD.product
        OR NEW.workflow IS DISTINCT FROM OLD.workflow
        OR NEW.run_key IS DISTINCT FROM OLD.run_key
        OR NEW.timer_key IS DISTINCT FROM OLD.timer_key
        OR NEW.node_id IS DISTINCT FROM OLD.node_id
        OR NEW.payload IS DISTINCT FROM OLD.payload
        OR NEW.created_at IS DISTINCT FROM OLD.created_at
        OR NEW.version <> OLD.version + 1
        OR NEW.claim_fence < OLD.claim_fence
        OR NEW.claim_count < OLD.claim_count
        OR NEW.updated_at < OLD.updated_at THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_TIMER_CAS_INVALID' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER workflow_graph_timer_guard BEFORE INSERT OR UPDATE OR DELETE ON workflow_graph_timers
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_timer_guard();
DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); BEGIN
    IF right(current_user, 10) = '_migration' AND EXISTS (SELECT 1 FROM pg_roles WHERE rolname = app_role) THEN
        EXECUTE format('GRANT SELECT, INSERT, UPDATE ON workflow_graph_timers TO %I', app_role);
    END IF;
END; $$;
