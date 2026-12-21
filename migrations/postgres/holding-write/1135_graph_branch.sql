CREATE TABLE workflow_graph_branches (
    company_id TEXT NOT NULL CHECK (char_length(company_id) > 0),
    product TEXT NOT NULL CHECK (char_length(product) > 0),
    workflow TEXT NOT NULL CHECK (char_length(workflow) > 0),
    run_key TEXT NOT NULL CHECK (char_length(run_key) BETWEEN 1 AND 200),
    branch_key TEXT NOT NULL CHECK (char_length(branch_key) BETWEEN 1 AND 200),
    node_id TEXT NOT NULL CHECK (char_length(node_id) BETWEEN 1 AND 128),
    graph_version BIGINT NOT NULL CHECK (graph_version > 0 AND graph_version <= 9007199254740991),
    plan JSONB NOT NULL CHECK (COALESCE(
        jsonb_typeof(plan) = 'object'
        AND octet_length(plan::TEXT) <= 524288,
        FALSE)),
    winning_branch TEXT NOT NULL CHECK (char_length(winning_branch) BETWEEN 1 AND 200),
    winning_target TEXT NOT NULL CHECK (char_length(winning_target) BETWEEN 1 AND 128),
    winning_priority BIGINT NOT NULL CHECK (winning_priority >= -2147483648 AND winning_priority <= 2147483647),
    winning_fallback BOOLEAN NOT NULL,
    base_revision BIGINT NOT NULL CHECK (base_revision >= 0 AND base_revision <= 9007199254740991),
    lease_fence BIGINT NOT NULL CHECK (lease_fence >= 1 AND lease_fence <= 9007199254740991),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    updated_at BIGINT NOT NULL CHECK (updated_at > 0),
    PRIMARY KEY (company_id, product, workflow, run_key, branch_key),
    FOREIGN KEY (company_id, product, workflow, run_key)
        REFERENCES workflow_graph_runs (company_id, product, workflow, run_key)
        ON DELETE RESTRICT ON UPDATE RESTRICT,
    FOREIGN KEY (company_id, product, workflow, graph_version)
        REFERENCES workflow_graph_revisions (company_id, product, workflow, version)
        ON DELETE RESTRICT ON UPDATE RESTRICT,
    CHECK (updated_at = created_at)
);
CREATE FUNCTION workflow_graph_branch_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'WORKFLOW_GRAPH_BRANCH_IMMUTABLE' USING ERRCODE = '23514';
END $$;
CREATE TRIGGER workflow_graph_branch_immutable BEFORE UPDATE OR DELETE ON workflow_graph_branches
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_branch_immutable();
DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); BEGIN
    IF right(current_user, 10) = '_migration' AND EXISTS (SELECT 1 FROM pg_roles WHERE rolname = app_role) THEN
        EXECUTE format('GRANT SELECT, INSERT ON workflow_graph_branches TO %I', app_role);
    END IF;
END; $$;
