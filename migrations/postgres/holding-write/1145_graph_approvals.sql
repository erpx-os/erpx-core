CREATE TABLE workflow_graph_approvals (
    company_id TEXT NOT NULL CHECK (char_length(company_id) > 0),
    product TEXT NOT NULL CHECK (char_length(product) > 0),
    workflow TEXT NOT NULL CHECK (char_length(workflow) > 0),
    run_key TEXT NOT NULL CHECK (char_length(run_key) BETWEEN 1 AND 200),
    node_id TEXT NOT NULL CHECK (char_length(node_id) BETWEEN 1 AND 128),
    iteration BIGINT NOT NULL CHECK (iteration >= 0 AND iteration <= 4294967295),
    graph_version BIGINT NOT NULL CHECK (graph_version >= 1 AND graph_version <= 9007199254740991),
    revision BIGINT NOT NULL CHECK (revision >= 0 AND revision <= 9007199254740991),
    state JSONB NOT NULL CHECK (COALESCE(
        jsonb_typeof(state) = 'object'
        AND octet_length(state::TEXT) <= 589824,
        FALSE)),
    PRIMARY KEY (company_id, product, workflow, run_key, node_id, iteration),
    FOREIGN KEY (company_id, product, workflow, run_key)
        REFERENCES workflow_graph_runs (company_id, product, workflow, run_key)
        ON DELETE RESTRICT ON UPDATE RESTRICT
);
CREATE FUNCTION workflow_graph_approval_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    run_status TEXT;
    run_version BIGINT;
    state_valid BOOLEAN;
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_APPROVAL_DELETE_FORBIDDEN' USING ERRCODE = '23514';
    END IF;
    SELECT status, version INTO run_status, run_version
        FROM workflow_graph_runs
        WHERE company_id = NEW.company_id AND product = NEW.product
            AND workflow = NEW.workflow AND run_key = NEW.run_key FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_APPROVAL_RUN_NOT_FOUND' USING ERRCODE = '23514';
    END IF;
    IF run_status IN ('completed', 'failed', 'cancelled') THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_APPROVAL_RUN_TERMINATED' USING ERRCODE = '23514';
    END IF;
    state_valid := COALESCE(
        jsonb_typeof(NEW.state) = 'object'
        AND octet_length(NEW.state::TEXT) <= 589824
        AND CASE WHEN jsonb_typeof(NEW.state) = 'object' THEN (SELECT count(*) FROM jsonb_object_keys(NEW.state) AS top_key(key)) ELSE -1 END = 18
        AND NEW.state ?& ARRAY['version', 'scope', 'pin', 'checkpoint', 'approverUserId', 'approverPool', 'requesterUserId', 'assigneeUserId', 'phase', 'status', 'revision', 'suspendedAt', 'expiresAt', 'decision', 'decidedBy', 'decisionKey', 'decidedAt', 'note']
        AND jsonb_typeof(NEW.state -> 'version') = 'number'
        AND (NEW.state -> 'version')::TEXT ~ '^-?[0-9]+$'
        AND (NEW.state -> 'version') = to_jsonb(2)
        AND jsonb_typeof(NEW.state -> 'scope') = 'object'
        AND CASE WHEN jsonb_typeof(NEW.state -> 'scope') = 'object' THEN (SELECT count(*) FROM jsonb_object_keys(NEW.state -> 'scope') AS scope_key(key)) ELSE -1 END = 4
        AND (NEW.state -> 'scope') ?& ARRAY['tenantId', 'runId', 'nodeId', 'iteration']
        AND jsonb_typeof(NEW.state -> 'scope' -> 'tenantId') = 'string'
        AND char_length(NEW.state -> 'scope' ->> 'tenantId') BETWEEN 1 AND 128
        AND (NEW.state -> 'scope' ->> 'tenantId') !~ '[[:space:][:cntrl:]]'
        AND (NEW.state -> 'scope' ->> 'tenantId') = NEW.company_id
        AND jsonb_typeof(NEW.state -> 'scope' -> 'runId') = 'string'
        AND char_length(NEW.state -> 'scope' ->> 'runId') BETWEEN 1 AND 128
        AND (NEW.state -> 'scope' ->> 'runId') !~ '[[:space:][:cntrl:]]'
        AND (NEW.state -> 'scope' ->> 'runId') = NEW.run_key
        AND jsonb_typeof(NEW.state -> 'scope' -> 'nodeId') = 'string'
        AND char_length(NEW.state -> 'scope' ->> 'nodeId') BETWEEN 1 AND 128
        AND (NEW.state -> 'scope' ->> 'nodeId') !~ '[[:space:][:cntrl:]]'
        AND (NEW.state -> 'scope' ->> 'nodeId') = NEW.node_id
        AND jsonb_typeof(NEW.state -> 'scope' -> 'iteration') = 'number'
        AND (NEW.state -> 'scope' -> 'iteration')::TEXT ~ '^-?[0-9]+$'
        AND (NEW.state -> 'scope' -> 'iteration') = to_jsonb(NEW.iteration)
        AND jsonb_typeof(NEW.state -> 'pin') = 'object'
        AND CASE WHEN jsonb_typeof(NEW.state -> 'pin') = 'object' THEN (SELECT count(*) FROM jsonb_object_keys(NEW.state -> 'pin') AS pin_key(key)) ELSE -1 END = 3
        AND (NEW.state -> 'pin') ?& ARRAY['graphId', 'graphRevision', 'graphSchemaVersion']
        AND jsonb_typeof(NEW.state -> 'pin' -> 'graphId') = 'string'
        AND char_length(NEW.state -> 'pin' ->> 'graphId') BETWEEN 1 AND 128
        AND (NEW.state -> 'pin' ->> 'graphId') !~ '[[:space:][:cntrl:]]'
        AND (NEW.state -> 'pin' ->> 'graphId') = NEW.workflow
        AND jsonb_typeof(NEW.state -> 'pin' -> 'graphRevision') = 'number'
        AND (NEW.state -> 'pin' -> 'graphRevision')::TEXT ~ '^-?[0-9]+$'
        AND (NEW.state -> 'pin' -> 'graphRevision') = to_jsonb(NEW.graph_version)
        AND (NEW.state -> 'pin' -> 'graphRevision') = to_jsonb(run_version)
        AND (NEW.state -> 'pin' -> 'graphSchemaVersion') = to_jsonb(1)
        AND jsonb_typeof(NEW.state -> 'checkpoint') = 'object'
        AND (NEW.state -> 'checkpoint' -> 'pin') = (NEW.state -> 'pin')
        AND jsonb_typeof(NEW.state -> 'checkpoint' -> 'scope' -> 'tenantId') = 'string'
        AND (NEW.state -> 'checkpoint' -> 'scope' ->> 'tenantId') = NEW.company_id
        AND jsonb_typeof(NEW.state -> 'checkpoint' -> 'scope' -> 'runId') = 'string'
        AND (NEW.state -> 'checkpoint' -> 'scope' ->> 'runId') = NEW.run_key
        AND jsonb_typeof(NEW.state -> 'checkpoint' -> 'currentNode') = 'string'
        AND (NEW.state -> 'checkpoint' ->> 'currentNode') = NEW.node_id
        AND jsonb_typeof(NEW.state -> 'checkpoint' -> 'status') = 'string'
        AND (NEW.state -> 'checkpoint' ->> 'status') IN ('waiting', 'running')
        AND CASE WHEN jsonb_typeof(NEW.state -> 'checkpoint' -> 'steps') = 'array' THEN NOT EXISTS (SELECT 1 FROM jsonb_array_elements(NEW.state -> 'checkpoint' -> 'steps') AS step_value(value) WHERE (value ->> 'nodeId') = NEW.node_id) ELSE FALSE END,
        FALSE);
    IF NOT state_valid THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_APPROVAL_STATE_INVALID' USING ERRCODE = '23514';
    END IF;
    state_valid := COALESCE(
        jsonb_typeof(NEW.state -> 'approverUserId') = 'string'
        AND char_length(NEW.state ->> 'approverUserId') BETWEEN 1 AND 128
        AND (NEW.state ->> 'approverUserId') !~ '[[:space:][:cntrl:]]'
        AND jsonb_typeof(NEW.state -> 'approverPool') = 'array'
        AND CASE WHEN jsonb_typeof(NEW.state -> 'approverPool') = 'array' THEN jsonb_array_length(NEW.state -> 'approverPool') ELSE -1 END BETWEEN 0 AND 64
        AND CASE WHEN jsonb_typeof(NEW.state -> 'approverPool') = 'array' THEN COALESCE((SELECT bool_and(jsonb_typeof(value) = 'string') FROM jsonb_array_elements(NEW.state -> 'approverPool') AS pool_value(value)), jsonb_array_length(NEW.state -> 'approverPool') = 0) ELSE FALSE END
        AND CASE WHEN jsonb_typeof(NEW.state -> 'approverPool') = 'array' THEN COALESCE((SELECT bool_and(char_length(text_value) BETWEEN 1 AND 128 AND text_value !~ '[[:space:][:cntrl:]]') FROM jsonb_array_elements_text(NEW.state -> 'approverPool') AS pool_text(text_value)), jsonb_array_length(NEW.state -> 'approverPool') = 0) ELSE FALSE END
        AND CASE WHEN jsonb_typeof(NEW.state -> 'approverPool') = 'array' THEN NOT EXISTS (
            SELECT 1
            FROM jsonb_array_elements_text(NEW.state -> 'approverPool') WITH ORDINALITY AS pool_row(text_value, pos)
            JOIN jsonb_array_elements_text(NEW.state -> 'approverPool') WITH ORDINALITY AS next_pool(text_value, pos)
                ON next_pool.pos = pool_row.pos + 1
            WHERE NOT (pool_row.text_value COLLATE "C" < next_pool.text_value COLLATE "C")
        ) ELSE FALSE END
        AND jsonb_typeof(NEW.state -> 'requesterUserId') = 'string'
        AND char_length(NEW.state ->> 'requesterUserId') BETWEEN 1 AND 128
        AND (NEW.state ->> 'requesterUserId') !~ '[[:space:][:cntrl:]]'
        AND (jsonb_typeof(NEW.state -> 'assigneeUserId') = 'null'
            OR (jsonb_typeof(NEW.state -> 'assigneeUserId') = 'string'
                AND char_length(NEW.state ->> 'assigneeUserId') BETWEEN 1 AND 128
                AND (NEW.state ->> 'assigneeUserId') !~ '[[:space:][:cntrl:]]'))
        AND jsonb_typeof(NEW.state -> 'phase') = 'string'
        AND (NEW.state ->> 'phase') IN ('start', 'completion')
        AND jsonb_typeof(NEW.state -> 'status') = 'string'
        AND (NEW.state ->> 'status') IN ('pending', 'approved', 'rejected', 'expired')
        AND jsonb_typeof(NEW.state -> 'revision') = 'number'
        AND (NEW.state -> 'revision')::TEXT ~ '^-?[0-9]+$'
        AND (NEW.state -> 'revision') = to_jsonb(NEW.revision)
        AND CASE WHEN (NEW.state -> 'suspendedAt')::TEXT ~ '^-?[0-9]+$'
                AND (NEW.state -> 'expiresAt')::TEXT ~ '^-?[0-9]+$'
                AND char_length(NEW.state ->> 'suspendedAt') <= 19
                AND char_length(NEW.state ->> 'expiresAt') <= 19
            THEN (NEW.state ->> 'expiresAt')::NUMERIC > (NEW.state ->> 'suspendedAt')::NUMERIC
            ELSE FALSE END
        AND CASE (NEW.state ->> 'status')
            WHEN 'pending' THEN
                jsonb_typeof(NEW.state -> 'decision') = 'null'
                AND jsonb_typeof(NEW.state -> 'decidedBy') = 'null'
                AND jsonb_typeof(NEW.state -> 'decisionKey') = 'null'
                AND jsonb_typeof(NEW.state -> 'decidedAt') = 'null'
                AND jsonb_typeof(NEW.state -> 'note') = 'null'
            WHEN 'expired' THEN
                jsonb_typeof(NEW.state -> 'decision') = 'null'
                AND jsonb_typeof(NEW.state -> 'decidedBy') = 'null'
                AND jsonb_typeof(NEW.state -> 'decisionKey') = 'null'
                AND jsonb_typeof(NEW.state -> 'decidedAt') = 'null'
                AND jsonb_typeof(NEW.state -> 'note') = 'null'
            WHEN 'approved' THEN
                (NEW.state ->> 'decision') = 'approve'
                AND jsonb_typeof(NEW.state -> 'decidedBy') = 'string'
                AND char_length(NEW.state ->> 'decidedBy') BETWEEN 1 AND 128
                AND (NEW.state ->> 'decidedBy') !~ '[[:space:][:cntrl:]]'
                AND jsonb_typeof(NEW.state -> 'decisionKey') = 'string'
                AND char_length(NEW.state ->> 'decisionKey') BETWEEN 1 AND 128
                AND (NEW.state ->> 'decisionKey') !~ '[[:space:][:cntrl:]]'
                AND ((NEW.state ->> 'decidedBy') = (NEW.state ->> 'approverUserId')
                    OR (CASE WHEN jsonb_typeof(NEW.state -> 'approverPool') = 'array' THEN EXISTS (SELECT 1 FROM jsonb_array_elements_text(NEW.state -> 'approverPool') AS pool_text(text_value) WHERE text_value = (NEW.state ->> 'decidedBy')) ELSE FALSE END))
                AND (jsonb_typeof(NEW.state -> 'assigneeUserId') = 'null' OR (NEW.state ->> 'decidedBy') <> (NEW.state ->> 'assigneeUserId'))
                AND ((NEW.state ->> 'phase') = 'completion' OR (NEW.state ->> 'decidedBy') <> (NEW.state ->> 'requesterUserId'))
                AND CASE WHEN (NEW.state -> 'decidedAt')::TEXT ~ '^-?[0-9]+$'
                        AND (NEW.state -> 'suspendedAt')::TEXT ~ '^-?[0-9]+$'
                        AND (NEW.state -> 'expiresAt')::TEXT ~ '^-?[0-9]+$'
                        AND char_length(NEW.state ->> 'decidedAt') <= 19
                    THEN (NEW.state ->> 'decidedAt')::NUMERIC >= (NEW.state ->> 'suspendedAt')::NUMERIC
                        AND (NEW.state ->> 'decidedAt')::NUMERIC < (NEW.state ->> 'expiresAt')::NUMERIC
                    ELSE FALSE END
                AND (jsonb_typeof(NEW.state -> 'note') = 'null'
                    OR (jsonb_typeof(NEW.state -> 'note') = 'string' AND char_length(NEW.state ->> 'note') <= 2000))
            WHEN 'rejected' THEN
                (NEW.state ->> 'decision') = 'reject'
                AND jsonb_typeof(NEW.state -> 'decidedBy') = 'string'
                AND char_length(NEW.state ->> 'decidedBy') BETWEEN 1 AND 128
                AND (NEW.state ->> 'decidedBy') !~ '[[:space:][:cntrl:]]'
                AND jsonb_typeof(NEW.state -> 'decisionKey') = 'string'
                AND char_length(NEW.state ->> 'decisionKey') BETWEEN 1 AND 128
                AND (NEW.state ->> 'decisionKey') !~ '[[:space:][:cntrl:]]'
                AND ((NEW.state ->> 'decidedBy') = (NEW.state ->> 'approverUserId')
                    OR (CASE WHEN jsonb_typeof(NEW.state -> 'approverPool') = 'array' THEN EXISTS (SELECT 1 FROM jsonb_array_elements_text(NEW.state -> 'approverPool') AS pool_text(text_value) WHERE text_value = (NEW.state ->> 'decidedBy')) ELSE FALSE END))
                AND (jsonb_typeof(NEW.state -> 'assigneeUserId') = 'null' OR (NEW.state ->> 'decidedBy') <> (NEW.state ->> 'assigneeUserId'))
                AND ((NEW.state ->> 'phase') = 'completion' OR (NEW.state ->> 'decidedBy') <> (NEW.state ->> 'requesterUserId'))
                AND CASE WHEN (NEW.state -> 'decidedAt')::TEXT ~ '^-?[0-9]+$'
                        AND (NEW.state -> 'suspendedAt')::TEXT ~ '^-?[0-9]+$'
                        AND (NEW.state -> 'expiresAt')::TEXT ~ '^-?[0-9]+$'
                        AND char_length(NEW.state ->> 'decidedAt') <= 19
                    THEN (NEW.state ->> 'decidedAt')::NUMERIC >= (NEW.state ->> 'suspendedAt')::NUMERIC
                        AND (NEW.state ->> 'decidedAt')::NUMERIC < (NEW.state ->> 'expiresAt')::NUMERIC
                    ELSE FALSE END
                AND jsonb_typeof(NEW.state -> 'note') = 'string'
                AND char_length(NEW.state ->> 'note') BETWEEN 1 AND 2000
                AND btrim(NEW.state ->> 'note') <> ''
            ELSE FALSE
        END,
        FALSE);
    IF NOT state_valid THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_APPROVAL_STATE_INVALID' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'INSERT' THEN
        IF (NEW.state ->> 'status') <> 'pending' OR NEW.revision <> 0 THEN
            RAISE EXCEPTION 'WORKFLOW_GRAPH_APPROVAL_INSERT_INVALID' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF (OLD.state ->> 'status') <> 'pending' THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_APPROVAL_TERMINAL_IMMUTABLE' USING ERRCODE = '23514';
    END IF;
    IF NEW.company_id IS DISTINCT FROM OLD.company_id
        OR NEW.product IS DISTINCT FROM OLD.product
        OR NEW.workflow IS DISTINCT FROM OLD.workflow
        OR NEW.run_key IS DISTINCT FROM OLD.run_key
        OR NEW.node_id IS DISTINCT FROM OLD.node_id
        OR NEW.iteration IS DISTINCT FROM OLD.iteration
        OR NEW.graph_version IS DISTINCT FROM OLD.graph_version
        OR NEW.revision <> OLD.revision + 1
        OR (NEW.state ->> 'status') NOT IN ('approved', 'rejected')
        OR (NEW.state -> 'version') IS DISTINCT FROM (OLD.state -> 'version')
        OR (NEW.state -> 'scope') IS DISTINCT FROM (OLD.state -> 'scope')
        OR (NEW.state -> 'pin') IS DISTINCT FROM (OLD.state -> 'pin')
        OR (NEW.state -> 'checkpoint') IS DISTINCT FROM (OLD.state -> 'checkpoint')
        OR (NEW.state -> 'approverUserId') IS DISTINCT FROM (OLD.state -> 'approverUserId')
        OR (NEW.state -> 'approverPool') IS DISTINCT FROM (OLD.state -> 'approverPool')
        OR (NEW.state -> 'requesterUserId') IS DISTINCT FROM (OLD.state -> 'requesterUserId')
        OR (NEW.state -> 'assigneeUserId') IS DISTINCT FROM (OLD.state -> 'assigneeUserId')
        OR (NEW.state -> 'phase') IS DISTINCT FROM (OLD.state -> 'phase')
        OR (NEW.state -> 'suspendedAt') IS DISTINCT FROM (OLD.state -> 'suspendedAt')
        OR (NEW.state -> 'expiresAt') IS DISTINCT FROM (OLD.state -> 'expiresAt') THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_APPROVAL_CAS_INVALID' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER workflow_graph_approval_guard BEFORE INSERT OR UPDATE OR DELETE ON workflow_graph_approvals
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_approval_guard();
DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); BEGIN
    IF right(current_user, 10) = '_migration' AND EXISTS (SELECT 1 FROM pg_roles WHERE rolname = app_role) THEN
        EXECUTE format('GRANT SELECT, INSERT, UPDATE ON workflow_graph_approvals TO %I', app_role);
    END IF;
END; $$;
