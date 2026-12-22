CREATE TABLE crm_vip_reward_grants (
    company_id TEXT NOT NULL CHECK (char_length(btrim(company_id)) > 0 AND char_length(company_id) <= 200 AND company_id !~ '[[:cntrl:]]'),
    branch_id TEXT NOT NULL CHECK (char_length(btrim(branch_id)) > 0 AND char_length(branch_id) <= 200 AND branch_id !~ '[[:cntrl:]]'),
    sale_id TEXT NOT NULL CHECK (char_length(btrim(sale_id)) > 0 AND char_length(sale_id) <= 200 AND sale_id !~ '[[:cntrl:]]'),
    party_id TEXT NOT NULL CHECK (char_length(btrim(party_id)) > 0 AND char_length(party_id) <= 200 AND party_id !~ '[[:cntrl:]]'),
    rule_id TEXT NOT NULL CHECK (char_length(btrim(rule_id)) > 0 AND char_length(rule_id) <= 200 AND rule_id !~ '[[:cntrl:]]'),
    graph_run_id TEXT NOT NULL CHECK (char_length(btrim(graph_run_id)) > 0 AND char_length(graph_run_id) <= 200 AND graph_run_id !~ '[[:cntrl:]]'),
    approval_id TEXT NOT NULL CHECK (char_length(btrim(approval_id)) > 0 AND char_length(approval_id) <= 200 AND approval_id !~ '[[:cntrl:]]'),
    manager_id TEXT NOT NULL CHECK (char_length(btrim(manager_id)) > 0 AND char_length(manager_id) <= 200 AND manager_id !~ '[[:cntrl:]]'),
    currency TEXT NOT NULL CHECK (char_length(btrim(currency)) > 0 AND char_length(currency) <= 200 AND currency !~ '[[:cntrl:]]'),
    sale_version BIGINT NOT NULL CHECK (sale_version > 0),
    rule_revision BIGINT NOT NULL CHECK (rule_revision > 0),
    total_minor BIGINT NOT NULL CHECK (total_minor > 0),
    PRIMARY KEY (company_id, sale_id),
    UNIQUE (company_id, approval_id)
);
DO $$ DECLARE app_role TEXT := regexp_replace(current_user, '_migration$', '_app'); jobs_role TEXT := regexp_replace(current_user, '_migration$', '_jobs'); BEGIN
    IF right(current_user, 10) = '_migration' THEN
        IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = app_role) THEN
            EXECUTE format('REVOKE GRANT OPTION FOR ALL PRIVILEGES ON TABLE public.crm_vip_reward_grants FROM %I', app_role);
            EXECUTE format('REVOKE UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER, MAINTAIN ON TABLE public.crm_vip_reward_grants FROM %I', app_role);
            EXECUTE format('GRANT SELECT, INSERT ON TABLE public.crm_vip_reward_grants TO %I', app_role);
        END IF;
        IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = jobs_role) THEN
            EXECUTE format('REVOKE GRANT OPTION FOR ALL PRIVILEGES ON TABLE public.crm_vip_reward_grants FROM %I', jobs_role);
            EXECUTE format('REVOKE INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER, MAINTAIN ON TABLE public.crm_vip_reward_grants FROM %I', jobs_role);
        END IF;
    END IF;
END; $$;
