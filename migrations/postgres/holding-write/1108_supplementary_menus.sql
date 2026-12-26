CREATE TABLE supplementary_menu_published (
    company_id TEXT NOT NULL CHECK (company_id <> ''),
    menu_id TEXT NOT NULL CHECK (menu_id <> ''),
    version BIGINT NOT NULL CHECK (version > 0),
    state TEXT NOT NULL DEFAULT 'published' CHECK (state = 'published'),
    definition_json JSONB NOT NULL,
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    updated_at BIGINT NOT NULL CHECK (updated_at > 0),
    PRIMARY KEY (company_id, menu_id)
);
CREATE INDEX supplementary_menu_published_company
    ON supplementary_menu_published (company_id, updated_at);
CREATE TABLE supplementary_menu_pending_review (
    company_id TEXT NOT NULL CHECK (company_id <> ''),
    menu_id TEXT NOT NULL CHECK (menu_id <> ''),
    draft_version BIGINT NOT NULL CHECK (draft_version > 0),
    definition_json JSONB NOT NULL,
    gate_json JSONB NOT NULL,
    actor_id TEXT,
    decision TEXT NOT NULL CHECK (decision IN ('pending', 'publish-approved', 'publish-denied', 'sent-for-review')),
    created_at BIGINT NOT NULL CHECK (created_at > 0),
    updated_at BIGINT NOT NULL CHECK (updated_at > 0),
    PRIMARY KEY (company_id, menu_id)
);
CREATE INDEX supplementary_menu_pending_review_company
    ON supplementary_menu_pending_review (company_id, updated_at);
CREATE TABLE supplementary_menu_assessments (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    company_id TEXT NOT NULL CHECK (company_id <> ''),
    menu_id TEXT NOT NULL CHECK (menu_id <> ''),
    published_version BIGINT NOT NULL CHECK (published_version >= 0),
    draft_version BIGINT NOT NULL CHECK (draft_version > 0),
    impact_level TEXT NOT NULL CHECK (impact_level IN ('low', 'medium', 'high', 'unknown')),
    reason_codes TEXT NOT NULL CHECK (reason_codes <> ''),
    decision TEXT NOT NULL CHECK (decision IN ('pending', 'publish-approved', 'publish-denied', 'sent-for-review')),
    actor_id TEXT,
    version_in_use BIGINT NOT NULL CHECK (version_in_use >= 0),
    gate_json JSONB NOT NULL,
    created_at BIGINT NOT NULL CHECK (created_at > 0)
);
CREATE INDEX supplementary_menu_assessments_menu
    ON supplementary_menu_assessments (company_id, menu_id, id);
CREATE FUNCTION supplementary_menu_assessment_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'SUPPLEMENTARY_MENU_ASSESSMENT_IMMUTABLE' USING ERRCODE = '23514';
END $$;
CREATE TRIGGER supplementary_menu_assessment_guard
    BEFORE UPDATE OR DELETE ON supplementary_menu_assessments
    FOR EACH ROW EXECUTE FUNCTION supplementary_menu_assessment_guard();
