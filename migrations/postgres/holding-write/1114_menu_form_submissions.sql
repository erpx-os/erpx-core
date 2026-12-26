CREATE TABLE erpx_menu_form_submissions (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    company_id TEXT NOT NULL CHECK (btrim(company_id) <> '' AND company_id !~ '[[:cntrl:]]'),
    menu_id TEXT NOT NULL CHECK (btrim(menu_id) <> '' AND menu_id !~ '[[:cntrl:]]'),
    menu_version BIGINT NOT NULL CHECK (menu_version > 0),
    idempotency_key TEXT NOT NULL CHECK (btrim(idempotency_key) <> '' AND char_length(idempotency_key) <= 200 AND idempotency_key !~ '[[:cntrl:]]'),
    actor_id TEXT NOT NULL CHECK (btrim(actor_id) <> '' AND char_length(actor_id) <= 180 AND actor_id !~ '[[:cntrl:]]'),
    collection TEXT NOT NULL CHECK (btrim(collection) <> '' AND collection !~ '[[:cntrl:]]'),
    values_json JSONB NOT NULL CHECK (jsonb_typeof(values_json) = 'object'),
    extension_values_json JSONB NOT NULL CHECK (jsonb_typeof(extension_values_json) = 'object'),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    CONSTRAINT erpx_menu_form_submissions_scope_key UNIQUE (company_id, menu_id, idempotency_key),
    CONSTRAINT erpx_menu_form_submissions_published_fk FOREIGN KEY (company_id, menu_id) REFERENCES supplementary_menu_published (company_id, menu_id)
);
CREATE INDEX erpx_menu_form_submissions_menu
    ON erpx_menu_form_submissions (company_id, menu_id, id);
CREATE INDEX erpx_menu_form_submissions_company
    ON erpx_menu_form_submissions (company_id, created_at);
CREATE FUNCTION erpx_menu_form_submission_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'ERPX_MENU_FORM_SUBMISSION_IMMUTABLE' USING ERRCODE = '23514';
END $$;
CREATE TRIGGER erpx_menu_form_submission_guard
    BEFORE UPDATE OR DELETE ON erpx_menu_form_submissions
    FOR EACH ROW EXECUTE FUNCTION erpx_menu_form_submission_guard();
