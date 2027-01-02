CREATE TABLE workflow_graph_subflow_steps (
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
    FOREIGN KEY (company_id, product, workflow, run_key)
        REFERENCES workflow_graph_runs (company_id, product, workflow, run_key)
        ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE FUNCTION workflow_graph_subflow_step_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'WORKFLOW_GRAPH_SUBFLOW_STEP_IMMUTABLE' USING ERRCODE = '23514';
END $$;
CREATE TRIGGER workflow_graph_subflow_step_immutable BEFORE UPDATE OR DELETE ON workflow_graph_subflow_steps
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_subflow_step_immutable();
CREATE FUNCTION workflow_graph_subflow_step_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    now_ms BIGINT := (extract(epoch FROM clock_timestamp()) * 1000)::bigint;
    run_status TEXT;
    run_fence BIGINT;
    run_until BIGINT;
    run_token TEXT;
    run_version BIGINT;
    max_seq BIGINT;
    envelope_valid BOOLEAN;
BEGIN
    SELECT status, lease_fence, lease_until, lease_token, version INTO run_status, run_fence, run_until, run_token, run_version
        FROM workflow_graph_runs
        WHERE company_id = NEW.company_id AND product = NEW.product
            AND workflow = NEW.workflow AND run_key = NEW.run_key FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_SUBFLOW_STEP_RUN_NOT_FOUND' USING ERRCODE = '23514';
    END IF;
    IF run_status IN ('completed', 'failed', 'cancelled') THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_SUBFLOW_STEP_RUN_TERMINATED' USING ERRCODE = '23514';
    END IF;
    IF run_status <> 'running' THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_SUBFLOW_STEP_RUN_NOT_RUNNING' USING ERRCODE = '23514';
    END IF;
    IF run_until IS NULL OR run_until <= now_ms THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_SUBFLOW_STEP_LEASE_STALE' USING ERRCODE = '23514';
    END IF;
    IF NEW.lease_fence <> run_fence THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_SUBFLOW_STEP_STALE_FENCE' USING ERRCODE = '23514';
    END IF;
    envelope_valid := COALESCE(
        jsonb_typeof(NEW.output) = 'object'
        AND CASE WHEN jsonb_typeof(NEW.output) = 'object' THEN (SELECT count(*) FROM jsonb_object_keys(NEW.output) AS top_key(key)) ELSE -1 END = 5
        AND NEW.output ?& ARRAY['kind', 'ownerHash', 'leaseFence', 'stackDigest', 'stack']
        AND jsonb_typeof(NEW.output -> 'kind') = 'string'
        AND (NEW.output ->> 'kind') IN ('graphSubflowInvoke', 'graphSubflowComplete')
        AND jsonb_typeof(NEW.output -> 'ownerHash') = 'string'
        AND (NEW.output ->> 'ownerHash') ~ '^[0-9a-f]{64}$'
        AND (NEW.output ->> 'ownerHash') = run_token
        AND jsonb_typeof(NEW.output -> 'stackDigest') = 'string'
        AND (NEW.output ->> 'stackDigest') ~ '^[0-9a-f]{64}$'
        AND jsonb_typeof(NEW.output -> 'leaseFence') = 'number'
        AND (NEW.output -> 'leaseFence')::TEXT ~ '^-?[0-9]+$'
        AND (NEW.output -> 'leaseFence') = to_jsonb(NEW.lease_fence)
        AND jsonb_typeof(NEW.output -> 'stack') = 'object'
        AND CASE WHEN jsonb_typeof(NEW.output -> 'stack') = 'object' THEN (SELECT count(*) FROM jsonb_object_keys(NEW.output -> 'stack') AS stack_key(key)) ELSE -1 END BETWEEN 7 AND 8
        AND (NEW.output -> 'stack') ?& ARRAY['version', 'tenantId', 'frames', 'revision', 'lastKey', 'lastOperation', 'lastOutputs']
        AND jsonb_typeof(NEW.output -> 'stack' -> 'version') = 'number'
        AND (NEW.output -> 'stack' -> 'version') = to_jsonb(1)
        AND jsonb_typeof(NEW.output -> 'stack' -> 'tenantId') = 'string'
        AND (NEW.output -> 'stack' ->> 'tenantId') = NEW.company_id
        AND jsonb_typeof(NEW.output -> 'stack' -> 'revision') = 'number'
        AND (NEW.output -> 'stack' -> 'revision')::TEXT ~ '^[0-9]+$'
        AND NEW.node_id = 'subflow-' || (NEW.output -> 'stack' ->> 'revision')
        AND jsonb_typeof(NEW.output -> 'stack' -> 'frames') = 'array'
        AND CASE WHEN jsonb_typeof(NEW.output -> 'stack' -> 'frames') = 'array' THEN jsonb_array_length(NEW.output -> 'stack' -> 'frames') ELSE -1 END BETWEEN 1 AND 16
        AND jsonb_typeof(NEW.output -> 'stack' -> 'frames' -> 0) = 'object'
        AND (NEW.output -> 'stack' -> 'frames' -> 0 ->> 'workflowId') = NEW.workflow
        AND (NEW.output -> 'stack' -> 'frames' -> 0 -> 'version') = to_jsonb(run_version)
        AND (NEW.output -> 'stack' -> 'frames' -> 0 ->> 'tenantId') = NEW.company_id,
        FALSE);
    IF NOT envelope_valid THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_SUBFLOW_STEP_ENVELOPE_INVALID' USING ERRCODE = '23514';
    END IF;
    SELECT COALESCE(max(seq), 0) INTO max_seq FROM workflow_graph_subflow_steps
        WHERE company_id = NEW.company_id AND product = NEW.product
            AND workflow = NEW.workflow AND run_key = NEW.run_key;
    IF max_seq >= 9007199254740991 OR NEW.seq <> max_seq + 1 THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_SUBFLOW_STEP_SEQUENCE_INVALID' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER workflow_graph_subflow_step_guard BEFORE INSERT ON workflow_graph_subflow_steps
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_subflow_step_guard();
DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); BEGIN
    IF right(current_user, 10) = '_migration' AND EXISTS (SELECT 1 FROM pg_roles WHERE rolname = app_role) THEN
        EXECUTE format('GRANT SELECT, INSERT ON workflow_graph_subflow_steps TO %I', app_role);
    END IF;
END; $$;
