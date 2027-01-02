ALTER TABLE erpx_menu_form_submissions ADD COLUMN preserved_json JSONB NOT NULL DEFAULT '{}'::jsonb CHECK (COALESCE(
    jsonb_typeof(preserved_json) = 'object'
    AND octet_length(preserved_json::text) <= 1048576,
    FALSE));
CREATE OR REPLACE FUNCTION erpx_menu_form_submission_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'ERPX_MENU_FORM_SUBMISSION_IMMUTABLE' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'UPDATE' THEN
        IF NEW.id IS DISTINCT FROM OLD.id
            OR NEW.company_id IS DISTINCT FROM OLD.company_id
            OR NEW.menu_id IS DISTINCT FROM OLD.menu_id
            OR NEW.idempotency_key IS DISTINCT FROM OLD.idempotency_key
            OR NEW.actor_id IS DISTINCT FROM OLD.actor_id
            OR NEW.branch_id IS DISTINCT FROM OLD.branch_id
            OR NEW.department_id IS DISTINCT FROM OLD.department_id
            OR NEW.collection IS DISTINCT FROM OLD.collection
            OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
            RAISE EXCEPTION 'ERPX_MENU_FORM_SUBMISSION_IMMUTABLE' USING ERRCODE = '23514';
        END IF;
    END IF;
    IF jsonb_typeof(NEW.values_json) = 'object'
        AND jsonb_typeof(NEW.preserved_json) = 'object'
        AND ((SELECT count(*) FROM jsonb_object_keys(NEW.preserved_json)) > 100
            OR EXISTS (
                SELECT 1 FROM jsonb_each(NEW.preserved_json) AS entry
                WHERE entry.value = 'null'::jsonb
                    OR entry.key IN ('id', 'company_id', 'menu_id', 'collection', 'version')
                    OR char_length(entry.key) NOT BETWEEN 1 AND 64
                    OR entry.key !~ '^[a-z][a-z0-9_]{0,63}$'
                    OR entry.key ~ '[\r\n]'
            )
            OR EXISTS (
                SELECT 1 FROM jsonb_object_keys(NEW.preserved_json) AS preserved_key
                WHERE preserved_key IN (SELECT jsonb_object_keys(NEW.values_json))
            )) THEN
        RAISE EXCEPTION 'ERPX_MENU_FORM_SUBMISSION_PRESERVED_INVALID' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
DROP TRIGGER erpx_menu_form_submission_guard ON erpx_menu_form_submissions;
CREATE TRIGGER erpx_menu_form_submission_guard
    BEFORE INSERT OR UPDATE OR DELETE ON erpx_menu_form_submissions
    FOR EACH ROW EXECUTE FUNCTION erpx_menu_form_submission_guard();
CREATE OR REPLACE FUNCTION erpx_menu_form_submission_published_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    persisted_version BIGINT;
BEGIN
    IF NEW.menu_version IS NOT DISTINCT FROM OLD.menu_version THEN
        RETURN NEW;
    END IF;
    SELECT menu_version INTO persisted_version
        FROM public.erpx_menu_form_submissions
        WHERE id = NEW.id;
    IF persisted_version IS NULL
        OR NOT EXISTS (
            SELECT 1 FROM public.supplementary_menu_published AS published
            WHERE published.company_id = NEW.company_id
                AND published.menu_id = NEW.menu_id
                AND published.state = 'published'
                AND published.version = persisted_version
                AND published.definition_json ->> 'companyId' = NEW.company_id
                AND published.definition_json ->> 'id' = NEW.menu_id
                AND published.definition_json ->> 'version' = persisted_version::text
        ) THEN
        RAISE EXCEPTION 'ERPX_MENU_FORM_SUBMISSION_IMMUTABLE' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
DROP TRIGGER IF EXISTS erpx_menu_form_submission_published_guard ON erpx_menu_form_submissions;
CREATE CONSTRAINT TRIGGER erpx_menu_form_submission_published_guard
    AFTER UPDATE OF menu_version ON erpx_menu_form_submissions
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION erpx_menu_form_submission_published_guard();
