CREATE OR REPLACE FUNCTION erpx_menu_form_submission_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'ERPX_MENU_FORM_SUBMISSION_IMMUTABLE' USING ERRCODE = '23514';
    END IF;
    IF NEW.id IS DISTINCT FROM OLD.id
        OR NEW.company_id IS DISTINCT FROM OLD.company_id
        OR NEW.menu_id IS DISTINCT FROM OLD.menu_id
        OR NEW.menu_version IS DISTINCT FROM OLD.menu_version
        OR NEW.idempotency_key IS DISTINCT FROM OLD.idempotency_key
        OR NEW.actor_id IS DISTINCT FROM OLD.actor_id
        OR NEW.collection IS DISTINCT FROM OLD.collection
        OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
        RAISE EXCEPTION 'ERPX_MENU_FORM_SUBMISSION_IMMUTABLE' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;
