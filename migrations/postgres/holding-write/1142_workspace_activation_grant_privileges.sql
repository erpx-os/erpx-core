DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); jobs_role TEXT := regexp_replace(current_user, '_migration$', '_jobs'); BEGIN
    IF right(current_user, 10) = '_migration' THEN
        IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = app_role) THEN
            EXECUTE format('REVOKE GRANT OPTION FOR ALL PRIVILEGES ON TABLE public.workspace_document_activation_grants FROM %I', app_role);
            EXECUTE format('REVOKE INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER ON TABLE public.workspace_document_activation_grants FROM %I', app_role);
        END IF;
        IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = jobs_role) THEN
            EXECUTE format('REVOKE GRANT OPTION FOR ALL PRIVILEGES ON TABLE public.workspace_document_activation_grants FROM %I', jobs_role);
            EXECUTE format('REVOKE INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER ON TABLE public.workspace_document_activation_grants FROM %I', jobs_role);
        END IF;
    END IF;
END; $$;
