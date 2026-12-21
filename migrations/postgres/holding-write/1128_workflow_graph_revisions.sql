CREATE TABLE workflow_graph_revisions (
    company_id TEXT NOT NULL CHECK (char_length(company_id) > 0),
    product TEXT NOT NULL CHECK (char_length(product) > 0),
    workflow TEXT NOT NULL CHECK (char_length(workflow) > 0),
    version BIGINT NOT NULL CHECK (version > 0 AND version <= 9007199254740991),
    schema_version BIGINT NOT NULL CHECK (schema_version = 1),
    graph_doc JSONB NOT NULL CHECK (COALESCE(
        jsonb_typeof(graph_doc) = 'object'
        AND graph_doc -> 'schemaVersion' = to_jsonb(schema_version)
        AND jsonb_typeof(graph_doc -> 'nodes') = 'array'
        AND jsonb_array_length(graph_doc -> 'nodes') BETWEEN 1 AND 512
        AND jsonb_typeof(graph_doc -> 'edges') = 'array'
        AND jsonb_array_length(graph_doc -> 'edges') <= 2048
        AND octet_length(graph_doc::TEXT) <= 524288,
        FALSE)),
    created_by TEXT NOT NULL CHECK (char_length(created_by) > 0),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    PRIMARY KEY (company_id, product, workflow, version)
);
CREATE TABLE workflow_graph_active (
    company_id TEXT NOT NULL CHECK (char_length(company_id) > 0),
    product TEXT NOT NULL CHECK (char_length(product) > 0),
    workflow TEXT NOT NULL CHECK (char_length(workflow) > 0),
    version BIGINT NOT NULL CHECK (version > 0 AND version <= 9007199254740991),
    pointer_version BIGINT NOT NULL CHECK (pointer_version > 0 AND pointer_version <= 9007199254740991),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    updated_at BIGINT NOT NULL CHECK (updated_at > 0),
    PRIMARY KEY (company_id, product, workflow),
    FOREIGN KEY (company_id, product, workflow, version)
        REFERENCES workflow_graph_revisions (company_id, product, workflow, version)
        ON DELETE RESTRICT ON UPDATE RESTRICT,
    CHECK (updated_at >= created_at)
);
CREATE FUNCTION workflow_graph_revision_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'WORKFLOW_GRAPH_REVISION_IMMUTABLE' USING ERRCODE = '23514';
END $$;
CREATE TRIGGER workflow_graph_revision_immutable BEFORE UPDATE OR DELETE ON workflow_graph_revisions
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_revision_immutable();
CREATE FUNCTION workflow_graph_active_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_ACTIVE_DELETE_FORBIDDEN' USING ERRCODE = '23514';
    END IF;
    IF NEW.company_id IS DISTINCT FROM OLD.company_id
        OR NEW.product IS DISTINCT FROM OLD.product
        OR NEW.workflow IS DISTINCT FROM OLD.workflow
        OR NEW.created_at IS DISTINCT FROM OLD.created_at
        OR NEW.pointer_version <> OLD.pointer_version + 1
        OR NEW.updated_at < OLD.updated_at THEN
        RAISE EXCEPTION 'WORKFLOW_GRAPH_ACTIVE_CAS_INVALID' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER workflow_graph_active_guard BEFORE UPDATE OR DELETE ON workflow_graph_active
    FOR EACH ROW EXECUTE FUNCTION workflow_graph_active_guard();
DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); BEGIN
    IF right(current_user, 10) = '_migration' AND EXISTS (SELECT 1 FROM pg_roles WHERE rolname = app_role) THEN
        EXECUTE format('GRANT SELECT, INSERT ON workflow_graph_revisions TO %I', app_role);
        EXECUTE format('GRANT SELECT, INSERT, UPDATE ON workflow_graph_active TO %I', app_role);
    END IF;
END; $$;
