CREATE TABLE workspace_document_revisions (
    company_id TEXT NOT NULL CHECK (char_length(company_id) BETWEEN 1 AND 180),
    workspace_id TEXT NOT NULL CHECK (char_length(workspace_id) BETWEEN 1 AND 180),
    menu_id TEXT NOT NULL CHECK (char_length(menu_id) BETWEEN 1 AND 180),
    version BIGINT NOT NULL CHECK (version > 0 AND version <= 9007199254740991),
    state TEXT NOT NULL CHECK (state IN ('draft', 'published', 'disabled')),
    content_hash TEXT NOT NULL CHECK (content_hash ~ '^[0-9a-f]{64}$'),
    document_json JSONB NOT NULL CHECK (COALESCE(
        jsonb_typeof(document_json) = 'object'
        AND document_json -> 'id' = to_jsonb(workspace_id)
        AND document_json -> 'companyId' = to_jsonb(company_id)
        AND document_json -> 'menuId' = to_jsonb(menu_id)
        AND document_json -> 'version' = to_jsonb(version)
        AND document_json -> 'state' = to_jsonb(state)
        AND jsonb_typeof(document_json -> 'title') = 'string'
        AND jsonb_typeof(document_json -> 'pages') = 'array'
        AND octet_length(document_json::text) <= 4194304,
        FALSE)),
    created_by TEXT NOT NULL CHECK (char_length(created_by) BETWEEN 1 AND 180),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    PRIMARY KEY (company_id, workspace_id, version)
);
CREATE INDEX workspace_document_revisions_menu
    ON workspace_document_revisions (company_id, menu_id, version);
CREATE INDEX workspace_document_revisions_company
    ON workspace_document_revisions (company_id, created_at);
CREATE TABLE workspace_document_active (
    company_id TEXT NOT NULL CHECK (char_length(company_id) BETWEEN 1 AND 180),
    workspace_id TEXT NOT NULL CHECK (char_length(workspace_id) BETWEEN 1 AND 180),
    menu_id TEXT NOT NULL CHECK (char_length(menu_id) BETWEEN 1 AND 180),
    version BIGINT NOT NULL CHECK (version > 0 AND version <= 9007199254740991),
    pointer_version BIGINT NOT NULL CHECK (pointer_version > 0 AND pointer_version <= 9007199254740991),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    updated_at BIGINT NOT NULL CHECK (updated_at > 0),
    PRIMARY KEY (company_id, workspace_id),
    FOREIGN KEY (company_id, workspace_id, version)
        REFERENCES workspace_document_revisions (company_id, workspace_id, version)
        ON DELETE RESTRICT ON UPDATE RESTRICT,
    CHECK (updated_at >= created_at)
);
CREATE TABLE workspace_document_activation_grants (
    grant_id TEXT NOT NULL CHECK (char_length(grant_id) BETWEEN 1 AND 180),
    company_id TEXT NOT NULL CHECK (char_length(company_id) BETWEEN 1 AND 180),
    workspace_id TEXT NOT NULL CHECK (char_length(workspace_id) BETWEEN 1 AND 180),
    menu_id TEXT NOT NULL CHECK (char_length(menu_id) BETWEEN 1 AND 180),
    candidate_version BIGINT NOT NULL CHECK (candidate_version > 0 AND candidate_version <= 9007199254740991),
    candidate_hash TEXT NOT NULL CHECK (candidate_hash ~ '^[0-9a-f]{64}$'),
    baseline_version BIGINT NOT NULL CHECK (baseline_version > 0 AND baseline_version <= 9007199254740991),
    baseline_hash TEXT NOT NULL CHECK (baseline_hash ~ '^[0-9a-f]{64}$'),
    menu_hash TEXT NOT NULL CHECK (menu_hash ~ '^[0-9a-f]{64}$'),
    actor_id TEXT NOT NULL CHECK (char_length(actor_id) BETWEEN 1 AND 180),
    expected_pointer_version BIGINT NOT NULL CHECK (expected_pointer_version >= 0 AND expected_pointer_version <= 9007199254740991),
    granted_at BIGINT NOT NULL CHECK (granted_at > 0),
    expires_at BIGINT NOT NULL CHECK (expires_at > granted_at),
    consumed_at BIGINT NULL,
    PRIMARY KEY (grant_id),
    CHECK (consumed_at IS NULL OR consumed_at >= granted_at)
);
CREATE INDEX workspace_document_activation_grants_scope
    ON workspace_document_activation_grants (company_id, workspace_id, candidate_version, expected_pointer_version)
    WHERE consumed_at IS NULL;
CREATE FUNCTION workspace_document_revision_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'WORKSPACE_DOCUMENT_REVISION_IMMUTABLE' USING ERRCODE = '23514';
END $$;
CREATE TRIGGER workspace_document_revision_immutable BEFORE UPDATE OR DELETE ON workspace_document_revisions
    FOR EACH ROW EXECUTE FUNCTION workspace_document_revision_immutable();
CREATE FUNCTION public.workspace_document_strip_presentation(p_value JSONB, p_in_props BOOLEAN) RETURNS JSONB LANGUAGE plpgsql IMMUTABLE SET search_path = pg_catalog, pg_temp AS $$
DECLARE
    prop_key TEXT;
    prop_value JSONB;
    item JSONB;
    result JSONB;
    parts JSONB;
BEGIN
    IF p_value IS NULL THEN
        RETURN NULL;
    END IF;
    IF jsonb_typeof(p_value) = 'object' THEN
        result := '{}'::JSONB;
        FOR prop_key, prop_value IN SELECT * FROM jsonb_each(p_value) LOOP
            IF p_in_props THEN
                IF prop_key <> 'label' THEN
                    result := result || jsonb_build_object(prop_key, public.workspace_document_strip_presentation(prop_value, TRUE));
                END IF;
            ELSIF prop_key IN ('title', 'label', 'text') THEN
                NULL;
            ELSIF prop_key = 'props' THEN
                result := result || jsonb_build_object(prop_key, public.workspace_document_strip_presentation(prop_value, TRUE));
            ELSE
                result := result || jsonb_build_object(prop_key, public.workspace_document_strip_presentation(prop_value, FALSE));
            END IF;
        END LOOP;
        RETURN result;
    ELSIF jsonb_typeof(p_value) = 'array' THEN
        parts := '[]'::JSONB;
        FOR item IN SELECT * FROM jsonb_array_elements(p_value) LOOP
            parts := parts || jsonb_build_array(public.workspace_document_strip_presentation(item, p_in_props));
        END LOOP;
        RETURN parts;
    ELSE
        RETURN p_value;
    END IF;
END $$;
CREATE FUNCTION workspace_document_grant_guard() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
    revision_hash TEXT;
    revision_creator TEXT;
    revision_state TEXT;
    baseline_hash_db TEXT;
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_DELETE_FORBIDDEN' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'INSERT' THEN
        SELECT content_hash, created_by, state INTO revision_hash, revision_creator, revision_state
            FROM public.workspace_document_revisions
            WHERE company_id = NEW.company_id AND workspace_id = NEW.workspace_id
              AND version = NEW.candidate_version AND menu_id = NEW.menu_id;
        IF revision_hash IS NULL OR revision_hash IS DISTINCT FROM NEW.candidate_hash THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_REVISION_MISMATCH' USING ERRCODE = '23514';
        END IF;
        IF revision_state IS DISTINCT FROM 'published' THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_NOT_PUBLISHED' USING ERRCODE = '23514';
        END IF;
        SELECT content_hash INTO baseline_hash_db
            FROM public.workspace_document_revisions
            WHERE company_id = NEW.company_id AND workspace_id = NEW.workspace_id
              AND version = NEW.baseline_version;
        IF baseline_hash_db IS NULL OR baseline_hash_db IS DISTINCT FROM NEW.baseline_hash THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_REVISION_MISMATCH' USING ERRCODE = '23514';
        END IF;
        IF revision_creator = NEW.actor_id THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_SAME_ACTOR' USING ERRCODE = '23514';
        END IF;
        IF NOT EXISTS (
            SELECT 1 FROM public.iam_members m
            WHERE m.company_id = NEW.company_id AND m.user_id = NEW.actor_id AND m.status = 'active'
        ) OR NOT EXISTS (
            SELECT 1 FROM public.assignments a
            WHERE a.company_id = NEW.company_id AND a.user_id = NEW.actor_id
              AND public.iam_assignment_active(a.id, NEW.granted_at)
              AND public.iam_principal_active(NEW.actor_id, NEW.company_id, NEW.granted_at)
        ) THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_PRINCIPAL_INACTIVE' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF OLD.consumed_at IS NOT NULL
        OR NEW.consumed_at IS NULL
        OR NEW.grant_id IS DISTINCT FROM OLD.grant_id
        OR NEW.company_id IS DISTINCT FROM OLD.company_id
        OR NEW.workspace_id IS DISTINCT FROM OLD.workspace_id
        OR NEW.menu_id IS DISTINCT FROM OLD.menu_id
        OR NEW.candidate_version IS DISTINCT FROM OLD.candidate_version
        OR NEW.candidate_hash IS DISTINCT FROM OLD.candidate_hash
        OR NEW.baseline_version IS DISTINCT FROM OLD.baseline_version
        OR NEW.baseline_hash IS DISTINCT FROM OLD.baseline_hash
        OR NEW.menu_hash IS DISTINCT FROM OLD.menu_hash
        OR NEW.actor_id IS DISTINCT FROM OLD.actor_id
        OR NEW.expected_pointer_version IS DISTINCT FROM OLD.expected_pointer_version
        OR NEW.granted_at IS DISTINCT FROM OLD.granted_at
        OR NEW.expires_at IS DISTINCT FROM OLD.expires_at THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_UPDATE_INVALID' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER workspace_document_grant_guard BEFORE INSERT OR UPDATE OR DELETE ON workspace_document_activation_grants
    FOR EACH ROW EXECUTE FUNCTION workspace_document_grant_guard();
CREATE FUNCTION workspace_document_active_guard() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
    revision_menu TEXT;
    revision_state TEXT;
    revision_hash TEXT;
    expected_pointer BIGINT;
    grant_key TEXT;
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_DELETE_FORBIDDEN' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'INSERT' THEN
        IF NEW.pointer_version <> 1 THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_CAS_INVALID' USING ERRCODE = '23514';
        END IF;
        expected_pointer := 0;
    ELSE
        IF NEW.company_id IS DISTINCT FROM OLD.company_id
            OR NEW.workspace_id IS DISTINCT FROM OLD.workspace_id
            OR NEW.created_at IS DISTINCT FROM OLD.created_at
            OR NEW.pointer_version <> OLD.pointer_version + 1
            OR NEW.updated_at < OLD.updated_at THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_CAS_INVALID' USING ERRCODE = '23514';
        END IF;
        expected_pointer := OLD.pointer_version;
    END IF;
    SELECT menu_id, state, content_hash INTO revision_menu, revision_state, revision_hash
        FROM public.workspace_document_revisions
        WHERE company_id = NEW.company_id AND workspace_id = NEW.workspace_id AND version = NEW.version;
    IF revision_menu IS NULL OR revision_menu IS DISTINCT FROM NEW.menu_id THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_MENU_MISMATCH' USING ERRCODE = '23514';
    END IF;
    IF revision_state IS DISTINCT FROM 'published' THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_NOT_PUBLISHED' USING ERRCODE = '23514';
    END IF;
    SELECT grant_id INTO grant_key FROM public.workspace_document_activation_grants
        WHERE company_id = NEW.company_id AND workspace_id = NEW.workspace_id
          AND menu_id = NEW.menu_id AND candidate_version = NEW.version
          AND candidate_hash = revision_hash
          AND expected_pointer_version = expected_pointer
          AND consumed_at IS NULL
          AND granted_at <= NEW.updated_at AND NEW.updated_at <= expires_at
        ORDER BY granted_at, grant_id
        LIMIT 1
        FOR UPDATE;
    IF grant_key IS NULL THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_ACTIVE_GRANT_REQUIRED' USING ERRCODE = '23514';
    END IF;
    UPDATE public.workspace_document_activation_grants SET consumed_at = NEW.updated_at WHERE grant_id = grant_key;
    RETURN NEW;
END $$;
CREATE TRIGGER workspace_document_active_guard BEFORE INSERT OR UPDATE OR DELETE ON workspace_document_active
    FOR EACH ROW EXECUTE FUNCTION workspace_document_active_guard();
CREATE FUNCTION public.workspace_document_create_activation_grant(
    p_grant_id TEXT,
    p_company_id TEXT,
    p_workspace_id TEXT,
    p_menu_id TEXT,
    p_candidate_version BIGINT,
    p_candidate_hash TEXT,
    p_baseline_version BIGINT,
    p_baseline_hash TEXT,
    p_menu_hash TEXT,
    p_actor_id TEXT,
    p_expected_pointer_version BIGINT,
    p_granted_at BIGINT,
    p_expires_at BIGINT,
    p_requires_organization BOOLEAN,
    p_required_roles TEXT[]
) RETURNS TEXT LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
    candidate_menu TEXT;
    candidate_state TEXT;
    candidate_hash_db TEXT;
    candidate_creator TEXT;
    candidate_doc JSONB;
    baseline_menu TEXT;
    baseline_hash_db TEXT;
    baseline_doc JSONB;
    active_version BIGINT;
    derived_organization BOOLEAN := FALSE;
    published_doc JSONB;
    draft_doc JSONB;
    field_name TEXT;
    pub_field JSONB;
    draft_field JSONB;
    pub_write TEXT[];
    pub_read TEXT[];
    pub_export TEXT[];
    draft_write TEXT[];
    draft_read TEXT[];
    draft_export TEXT[];
    derived_tags TEXT[] := '{}'::TEXT[];
    tmp_tags TEXT[];
    menu_tag TEXT;
    required_role TEXT;
BEGIN
    SELECT menu_id, state, content_hash, created_by, document_json
        INTO candidate_menu, candidate_state, candidate_hash_db, candidate_creator, candidate_doc
        FROM public.workspace_document_revisions
        WHERE company_id = p_company_id AND workspace_id = p_workspace_id AND version = p_candidate_version;
    IF NOT FOUND OR candidate_menu IS DISTINCT FROM p_menu_id
        OR candidate_hash_db IS DISTINCT FROM p_candidate_hash
        OR candidate_state IS DISTINCT FROM 'published' THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_REVISION_MISMATCH' USING ERRCODE = '23514';
    END IF;
    SELECT menu_id, content_hash, document_json
        INTO baseline_menu, baseline_hash_db, baseline_doc
        FROM public.workspace_document_revisions
        WHERE company_id = p_company_id AND workspace_id = p_workspace_id AND version = p_baseline_version;
    IF NOT FOUND OR baseline_hash_db IS DISTINCT FROM p_baseline_hash THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_REVISION_MISMATCH' USING ERRCODE = '23514';
    END IF;
    SELECT version INTO active_version
        FROM public.workspace_document_active
        WHERE company_id = p_company_id AND workspace_id = p_workspace_id;
    IF FOUND THEN
        IF active_version <> p_baseline_version THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_BASELINE_MISMATCH' USING ERRCODE = '23514';
        END IF;
    ELSIF p_baseline_version <> p_candidate_version OR p_baseline_hash IS DISTINCT FROM p_candidate_hash THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_BASELINE_MISMATCH' USING ERRCODE = '23514';
    END IF;
    IF p_actor_id = candidate_creator THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_SAME_ACTOR' USING ERRCODE = '23514';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM public.iam_members m
        WHERE m.company_id = p_company_id AND m.user_id = p_actor_id AND m.status = 'active'
    ) OR NOT EXISTS (
        SELECT 1 FROM public.assignments a
        WHERE a.company_id = p_company_id AND a.user_id = p_actor_id
          AND public.iam_assignment_active(a.id, p_granted_at)
          AND public.iam_principal_active(p_actor_id, p_company_id, p_granted_at)
    ) THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_PRINCIPAL_INACTIVE' USING ERRCODE = '23514';
    END IF;
    IF baseline_menu IS DISTINCT FROM candidate_menu THEN
        derived_organization := TRUE;
    END IF;
    IF public.workspace_document_strip_presentation(candidate_doc - 'version', FALSE)
        IS DISTINCT FROM public.workspace_document_strip_presentation(baseline_doc - 'version', FALSE) THEN
        derived_organization := TRUE;
    END IF;
    IF p_candidate_version <= p_baseline_version
        AND (candidate_doc - 'version') IS DISTINCT FROM (baseline_doc - 'version') THEN
        derived_organization := TRUE;
    END IF;
    IF baseline_menu = candidate_menu THEN
        SELECT definition_json INTO published_doc
            FROM public.supplementary_menu_published
            WHERE company_id = p_company_id AND menu_id = p_menu_id;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_MENU_NOT_FOUND' USING ERRCODE = '23514';
        END IF;
        SELECT definition_json INTO draft_doc
            FROM public.supplementary_menu_pending_review
            WHERE company_id = p_company_id AND menu_id = p_menu_id;
        IF NOT FOUND THEN
            draft_doc := published_doc;
        END IF;
        FOR field_name IN
            SELECT DISTINCT name FROM (
                SELECT f->>'name' AS name FROM jsonb_array_elements(COALESCE(published_doc->'fields', '[]'::JSONB)) f
                UNION ALL
                SELECT f->>'name' AS name FROM jsonb_array_elements(COALESCE(draft_doc->'fields', '[]'::JSONB)) f
            ) all_names
        LOOP
            pub_field := NULL;
            SELECT f INTO pub_field FROM jsonb_array_elements(COALESCE(published_doc->'fields', '[]'::JSONB)) f
                WHERE f->>'name' = field_name LIMIT 1;
            draft_field := NULL;
            SELECT f INTO draft_field FROM jsonb_array_elements(COALESCE(draft_doc->'fields', '[]'::JSONB)) f
                WHERE f->>'name' = field_name LIMIT 1;
            pub_write := CASE WHEN pub_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(pub_field->'audience'), 0) = 0 THEN ARRAY['*']::TEXT[]
                ELSE ARRAY(SELECT jsonb_array_elements_text(pub_field->'audience')) END;
            pub_read := CASE WHEN pub_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(pub_field->'readAudience'), 0) = 0 THEN pub_write
                ELSE ARRAY(SELECT jsonb_array_elements_text(pub_field->'readAudience')) END;
            pub_export := CASE WHEN pub_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(pub_field->'exportAudience'), 0) = 0 THEN pub_read
                ELSE ARRAY(SELECT jsonb_array_elements_text(pub_field->'exportAudience')) END;
            draft_write := CASE WHEN draft_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(draft_field->'audience'), 0) = 0 THEN ARRAY['*']::TEXT[]
                ELSE ARRAY(SELECT jsonb_array_elements_text(draft_field->'audience')) END;
            draft_read := CASE WHEN draft_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(draft_field->'readAudience'), 0) = 0 THEN draft_write
                ELSE ARRAY(SELECT jsonb_array_elements_text(draft_field->'readAudience')) END;
            draft_export := CASE WHEN draft_field IS NULL THEN ARRAY[]::TEXT[]
                WHEN COALESCE(jsonb_array_length(draft_field->'exportAudience'), 0) = 0 THEN draft_read
                ELSE ARRAY(SELECT jsonb_array_elements_text(draft_field->'exportAudience')) END;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(draft_write) AS tag EXCEPT SELECT unnest(pub_write)) gained;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(pub_write) AS tag EXCEPT SELECT unnest(draft_write)) lost;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(draft_read) AS tag EXCEPT SELECT unnest(pub_read)) gained;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(pub_read) AS tag EXCEPT SELECT unnest(draft_read)) lost;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(draft_export) AS tag EXCEPT SELECT unnest(pub_export)) gained;
            derived_tags := derived_tags || tmp_tags;
            SELECT COALESCE(array_agg(DISTINCT tag), '{}'::TEXT[]) INTO tmp_tags FROM (
                SELECT unnest(pub_export) AS tag EXCEPT SELECT unnest(draft_export)) lost;
            derived_tags := derived_tags || tmp_tags;
        END LOOP;
        IF cardinality(derived_tags) > 0 THEN
        FOREACH menu_tag IN ARRAY derived_tags LOOP
            IF menu_tag = '*' THEN
                derived_organization := TRUE;
            ELSIF NOT EXISTS (
                SELECT 1 FROM public.assignments a
                WHERE a.company_id = p_company_id AND a.user_id = p_actor_id
                  AND public.iam_assignment_active(a.id, p_granted_at)
                  AND public.iam_principal_active(p_actor_id, p_company_id, p_granted_at)
                  AND public.iam_role_allows(a.role, p_company_id, menu_tag)
            ) THEN
                RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_ROLE_REQUIRED' USING ERRCODE = '23514';
            END IF;
        END LOOP;
        END IF;
    END IF;
    IF (COALESCE(p_requires_organization, FALSE) OR derived_organization) AND NOT EXISTS (
        SELECT 1 FROM public.assignments a
        WHERE a.company_id = p_company_id AND a.user_id = p_actor_id
          AND public.iam_assignment_active(a.id, p_granted_at)
          AND public.iam_principal_active(p_actor_id, p_company_id, p_granted_at)
          AND public.iam_role_allows(a.role, p_company_id, 'organization.manage')
    ) THEN
        RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_ORGANIZATION_REQUIRED' USING ERRCODE = '23514';
    END IF;
    IF p_required_roles IS NOT NULL AND cardinality(p_required_roles) > 0 THEN
        FOREACH required_role IN ARRAY p_required_roles LOOP
            IF NOT EXISTS (
                SELECT 1 FROM public.assignments a
                WHERE a.company_id = p_company_id AND a.user_id = p_actor_id
                  AND public.iam_assignment_active(a.id, p_granted_at)
                  AND public.iam_principal_active(p_actor_id, p_company_id, p_granted_at)
                  AND public.iam_role_allows(a.role, p_company_id, required_role)
            ) THEN
                RAISE EXCEPTION 'WORKSPACE_DOCUMENT_GRANT_ROLE_REQUIRED' USING ERRCODE = '23514';
            END IF;
        END LOOP;
    END IF;
    INSERT INTO public.workspace_document_activation_grants(
        grant_id, company_id, workspace_id, menu_id, candidate_version, candidate_hash,
        baseline_version, baseline_hash, menu_hash, actor_id, expected_pointer_version,
        granted_at, expires_at)
    VALUES (
        p_grant_id, p_company_id, p_workspace_id, p_menu_id, p_candidate_version, p_candidate_hash,
        p_baseline_version, p_baseline_hash, p_menu_hash, p_actor_id, p_expected_pointer_version,
        p_granted_at, p_expires_at);
    RETURN p_grant_id;
END $$;
REVOKE ALL ON FUNCTION public.workspace_document_create_activation_grant(TEXT, TEXT, TEXT, TEXT, BIGINT, TEXT, BIGINT, TEXT, TEXT, TEXT, BIGINT, BIGINT, BIGINT, BOOLEAN, TEXT[]) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.workspace_document_strip_presentation(JSONB, BOOLEAN) FROM PUBLIC;
DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); BEGIN
    IF right(current_user, 10) = '_migration' AND EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = app_role) THEN
        EXECUTE format('GRANT SELECT, INSERT ON public.workspace_document_revisions TO %I', app_role);
        EXECUTE format('GRANT SELECT, INSERT, UPDATE ON public.workspace_document_active TO %I', app_role);
        EXECUTE format('GRANT SELECT ON public.workspace_document_activation_grants TO %I', app_role);
        EXECUTE format('GRANT EXECUTE ON FUNCTION public.workspace_document_create_activation_grant(TEXT, TEXT, TEXT, TEXT, BIGINT, TEXT, BIGINT, TEXT, TEXT, TEXT, BIGINT, BIGINT, BIGINT, BOOLEAN, TEXT[]) TO %I', app_role);
    END IF;
END; $$;
ALTER FUNCTION public.iam_assignment_active(text,bigint) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.iam_principal_active(text,text,bigint) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.iam_role_allows(text,text,text) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.iam_principal_active_before_external(text,text,bigint) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.iam_directory_observation_current(text,text,bigint) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.people_person_user(text,text,text) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.um_candidate_eligible(text,bigint) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.um_attachment_matches(text,text,text) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.um_group_member(text,text,text) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.um_person_in_unit(text,text,text) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.um_rule_matches(jsonb,jsonb) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.um_person_facts(text,text) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.um_descendant(text,text,text) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.people_case_active(text,bigint) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.people_legacy_case_active(text,bigint) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.people_application_active(text,bigint) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.people_lifecycle_grant_active(text,bigint) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.people_provision_grant_active(text,bigint) SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.work_cache_changed() SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.work_cache_revision_edit() SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION public.ensure_work_cache_coverage() SET search_path = pg_catalog, public, pg_temp;
