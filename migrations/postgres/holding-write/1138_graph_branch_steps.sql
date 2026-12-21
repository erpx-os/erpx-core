CREATE TABLE workflow_graph_branch_steps (
    company_id TEXT NOT NULL CHECK (char_length(company_id) > 0),
    product TEXT NOT NULL CHECK (char_length(product) > 0),
    workflow TEXT NOT NULL CHECK (char_length(workflow) > 0),
    run_key TEXT NOT NULL CHECK (char_length(run_key) BETWEEN 1 AND 200),
    join_id TEXT NOT NULL CHECK (char_length(join_id) BETWEEN 1 AND 128),
    iteration BIGINT NOT NULL CHECK (iteration >= 0 AND iteration <= 9007199254740991),
    branch_id TEXT NOT NULL CHECK (char_length(branch_id) BETWEEN 1 AND 128),
    seq BIGINT NOT NULL CHECK (seq > 0 AND seq <= 9007199254740991),
    step_key TEXT NOT NULL CHECK (char_length(step_key) BETWEEN 1 AND 200),
    node_id TEXT NOT NULL CHECK (char_length(node_id) BETWEEN 1 AND 128),
    next_node TEXT CHECK (next_node IS NULL OR char_length(next_node) BETWEEN 1 AND 128),
    output JSONB NOT NULL DEFAULT '{}'::jsonb CHECK (octet_length(output::TEXT) <= 524288),
    lease_fence BIGINT NOT NULL CHECK (lease_fence >= 1 AND lease_fence <= 9007199254740991),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    PRIMARY KEY (company_id, product, workflow, run_key, join_id, iteration, branch_id, seq),
    UNIQUE (company_id, product, workflow, run_key, join_id, iteration, branch_id, step_key),
    FOREIGN KEY (company_id, product, workflow, run_key, join_id, iteration)
        REFERENCES workflow_graph_joins (company_id, product, workflow, run_key, node_id, iteration)
        ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE FUNCTION workflow_graph_branch_step_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'WORKFLOW_GRAPH_BRANCH_STEP_IMMUTABLE' USING ERRCODE = '23514';
END $$;
CREATE TRIGGER workflow_graph_branch_step_immutable BEFORE UPDATE OR DELETE ON workflow_graph_branch_steps
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_branch_step_immutable();
CREATE FUNCTION workflow_graph_branch_step_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    now_ms BIGINT := (extract(epoch FROM clock_timestamp()) * 1000)::bigint;
    run_status TEXT;
    run_fence BIGINT;
    run_until BIGINT;
    join_state JSONB;
    join_status TEXT;
    join_revision BIGINT;
    expected_count BIGINT;
    receipts_count BIGINT;
    max_seq BIGINT;
    state_valid BOOLEAN;
BEGIN
    SELECT status, lease_fence, lease_until INTO run_status, run_fence, run_until
        FROM workflow_graph_runs
        WHERE company_id = NEW.company_id AND product = NEW.product
            AND workflow = NEW.workflow AND run_key = NEW.run_key FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_BRANCH_STEP_RUN_NOT_FOUND' USING ERRCODE = '23514';
    END IF;
    IF run_status IN ('completed', 'failed', 'cancelled') THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_BRANCH_STEP_RUN_TERMINATED' USING ERRCODE = '23514';
    END IF;
    IF run_status <> 'running' THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_BRANCH_STEP_RUN_NOT_RUNNING' USING ERRCODE = '23514';
    END IF;
    IF run_until IS NULL OR run_until <= now_ms THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_BRANCH_STEP_LEASE_STALE' USING ERRCODE = '23514';
    END IF;
    IF NEW.lease_fence <> run_fence THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_BRANCH_STEP_STALE_FENCE' USING ERRCODE = '23514';
    END IF;
    SELECT state, status, revision INTO join_state, join_status, join_revision
        FROM workflow_graph_joins
        WHERE company_id = NEW.company_id AND product = NEW.product
            AND workflow = NEW.workflow AND run_key = NEW.run_key
            AND node_id = NEW.join_id AND iteration = NEW.iteration FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_BRANCH_STEP_JOIN_NOT_FOUND' USING ERRCODE = '23514';
    END IF;
    IF jsonb_typeof(join_state -> 'expected') IS DISTINCT FROM 'array'
        OR jsonb_typeof(join_state -> 'receipts') IS DISTINCT FROM 'array' THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_BRANCH_STEP_JOIN_STATE_INVALID' USING ERRCODE = '23514';
    END IF;
    expected_count := jsonb_array_length(join_state -> 'expected');
    receipts_count := jsonb_array_length(join_state -> 'receipts');
    state_valid := COALESCE(
        jsonb_typeof(join_state) = 'object'
        AND CASE WHEN jsonb_typeof(join_state) = 'object' THEN (SELECT count(*) FROM jsonb_object_keys(join_state) AS top_key(key)) ELSE -1 END = 6
        AND join_state ?& ARRAY['version', 'scope', 'expected', 'receipts', 'revision', 'status']
        AND jsonb_typeof(join_state -> 'version') = 'number'
        AND (join_state -> 'version')::TEXT ~ '^-?[0-9]+$'
        AND (join_state -> 'version') = to_jsonb(1)
        AND jsonb_typeof(join_state -> 'scope') = 'object'
        AND CASE WHEN jsonb_typeof(join_state -> 'scope') = 'object' THEN (SELECT count(*) FROM jsonb_object_keys(join_state -> 'scope') AS scope_key(key)) ELSE -1 END = 4
        AND (join_state -> 'scope') ?& ARRAY['tenantId', 'runId', 'nodeId', 'iteration']
        AND jsonb_typeof(join_state -> 'scope' -> 'tenantId') = 'string'
        AND jsonb_typeof(join_state -> 'scope' -> 'runId') = 'string'
        AND jsonb_typeof(join_state -> 'scope' -> 'nodeId') = 'string'
        AND jsonb_typeof(join_state -> 'scope' -> 'iteration') = 'number'
        AND (join_state -> 'scope' -> 'iteration')::TEXT ~ '^-?[0-9]+$'
        AND (join_state -> 'scope' ->> 'tenantId') = NEW.company_id
        AND (join_state -> 'scope' ->> 'runId') = NEW.run_key
        AND (join_state -> 'scope' ->> 'nodeId') = NEW.join_id
        AND (join_state -> 'scope' -> 'iteration') = to_jsonb(NEW.iteration)
        AND NEW.iteration <= 4294967295
        AND char_length(join_state -> 'scope' ->> 'tenantId') BETWEEN 1 AND 128
        AND char_length(join_state -> 'scope' ->> 'runId') BETWEEN 1 AND 128
        AND char_length(join_state -> 'scope' ->> 'nodeId') BETWEEN 1 AND 128
        AND (join_state -> 'scope' ->> 'tenantId') !~ '[[:space:][:cntrl:]]'
        AND (join_state -> 'scope' ->> 'runId') !~ '[[:space:][:cntrl:]]'
        AND (join_state -> 'scope' ->> 'nodeId') !~ '[[:space:][:cntrl:]]'
        AND jsonb_typeof(join_state -> 'revision') = 'number'
        AND (join_state -> 'revision')::TEXT ~ '^-?[0-9]+$'
        AND (join_state -> 'revision') = to_jsonb(join_revision)
        AND jsonb_typeof(join_state -> 'status') = 'string'
        AND (join_state ->> 'status') IN ('pending', 'joined')
        AND (join_state ->> 'status') = join_status
        AND (join_status = 'joined') = (receipts_count = expected_count)
        AND expected_count BETWEEN 1 AND 512
        AND receipts_count = join_revision
        AND receipts_count <= expected_count
        AND CASE WHEN jsonb_typeof(join_state -> 'expected') = 'array' THEN COALESCE((SELECT bool_and(jsonb_typeof(value) = 'string') FROM jsonb_array_elements(join_state -> 'expected') AS expected_value(value)), FALSE) ELSE FALSE END
        AND CASE WHEN jsonb_typeof(join_state -> 'expected') = 'array' THEN COALESCE((SELECT bool_and(char_length(text_value) BETWEEN 1 AND 128) FROM jsonb_array_elements_text(join_state -> 'expected') AS expected_text(text_value)), FALSE) ELSE FALSE END
        AND CASE WHEN jsonb_typeof(join_state -> 'expected') = 'array' THEN COALESCE((SELECT bool_and(text_value !~ '[[:space:][:cntrl:]]') FROM jsonb_array_elements_text(join_state -> 'expected') AS expected_text(text_value)), FALSE) ELSE FALSE END
        AND CASE WHEN jsonb_typeof(join_state -> 'expected') = 'array' THEN (SELECT count(DISTINCT text_value) FROM jsonb_array_elements_text(join_state -> 'expected') AS expected_text(text_value)) ELSE -1 END = expected_count
        AND CASE WHEN jsonb_typeof(join_state -> 'expected') = 'array' THEN NOT EXISTS (
            SELECT 1
            FROM jsonb_array_elements_text(join_state -> 'expected') WITH ORDINALITY AS expected_row(text_value, pos)
            JOIN jsonb_array_elements_text(join_state -> 'expected') WITH ORDINALITY AS next_row(text_value, pos)
                ON next_row.pos = expected_row.pos + 1
            WHERE NOT (expected_row.text_value COLLATE "C" < next_row.text_value COLLATE "C")
        ) ELSE FALSE END
        AND CASE WHEN jsonb_typeof(join_state -> 'receipts') = 'array' THEN COALESCE((SELECT bool_and(jsonb_typeof(value) = 'object' AND CASE WHEN jsonb_typeof(value) = 'object' THEN (SELECT count(*) FROM jsonb_object_keys(value) AS receipt_key(key)) ELSE -1 END = 2 AND value ?& ARRAY['branch', 'key'] AND jsonb_typeof(value -> 'branch') = 'string' AND char_length(value ->> 'branch') BETWEEN 1 AND 128 AND (value ->> 'branch') !~ '[[:space:][:cntrl:]]' AND jsonb_typeof(value -> 'key') = 'string' AND char_length(value ->> 'key') BETWEEN 1 AND 128 AND (value ->> 'key') !~ '[[:space:][:cntrl:]]') FROM jsonb_array_elements(join_state -> 'receipts') AS receipt_value(value)), receipts_count = 0) ELSE FALSE END
        AND CASE WHEN jsonb_typeof(join_state -> 'receipts') = 'array' THEN NOT EXISTS (
            SELECT 1
            FROM jsonb_array_elements(join_state -> 'receipts') WITH ORDINALITY AS receipt_row(value, pos)
            JOIN jsonb_array_elements(join_state -> 'receipts') WITH ORDINALITY AS next_receipt(value, pos)
                ON next_receipt.pos = receipt_row.pos + 1
            WHERE NOT ((receipt_row.value ->> 'branch') COLLATE "C" < (next_receipt.value ->> 'branch') COLLATE "C")
        ) ELSE FALSE END
        AND CASE WHEN jsonb_typeof(join_state -> 'receipts') = 'array' AND jsonb_typeof(join_state -> 'expected') = 'array' THEN (SELECT count(*) FROM jsonb_array_elements(join_state -> 'receipts') AS receipt_row(value) WHERE NOT EXISTS (SELECT 1 FROM jsonb_array_elements_text(join_state -> 'expected') AS expected_text(text_value) WHERE text_value = (value ->> 'branch'))) ELSE -1 END = 0
        AND CASE WHEN jsonb_typeof(join_state -> 'receipts') = 'array' THEN (SELECT count(DISTINCT (value ->> 'branch')) FROM jsonb_array_elements(join_state -> 'receipts') AS receipt_value(value)) ELSE -1 END = receipts_count
        AND CASE WHEN jsonb_typeof(join_state -> 'receipts') = 'array' THEN (SELECT count(DISTINCT (value ->> 'key')) FROM jsonb_array_elements(join_state -> 'receipts') AS receipt_value(value)) ELSE -1 END = receipts_count,
        FALSE);
    IF NOT state_valid THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_BRANCH_STEP_JOIN_STATE_INVALID' USING ERRCODE = '23514';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM jsonb_array_elements_text(join_state -> 'expected') AS expected_text(text_value) WHERE text_value = NEW.branch_id) THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_BRANCH_STEP_BRANCH_UNKNOWN' USING ERRCODE = '23514';
    END IF;
    IF EXISTS (SELECT 1 FROM jsonb_array_elements(join_state -> 'receipts') AS receipt_row(value) WHERE (value ->> 'branch') = NEW.branch_id) THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_BRANCH_STEP_BRANCH_RECEIVED' USING ERRCODE = '23514';
    END IF;
    SELECT COALESCE(max(seq), 0) INTO max_seq FROM workflow_graph_branch_steps
        WHERE company_id = NEW.company_id AND product = NEW.product
            AND workflow = NEW.workflow AND run_key = NEW.run_key
            AND join_id = NEW.join_id AND iteration = NEW.iteration
            AND branch_id = NEW.branch_id;
    IF NEW.seq <> max_seq + 1 THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_BRANCH_STEP_SEQUENCE_INVALID' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER workflow_graph_branch_step_guard BEFORE INSERT ON workflow_graph_branch_steps
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_branch_step_guard();
DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); BEGIN
    IF right(current_user, 10) = '_migration' AND EXISTS (SELECT 1 FROM pg_roles WHERE rolname = app_role) THEN
        EXECUTE format('GRANT SELECT, INSERT ON workflow_graph_branch_steps TO %I', app_role);
    END IF;
END; $$;
