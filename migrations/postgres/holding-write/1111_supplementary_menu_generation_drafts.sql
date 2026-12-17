CREATE TABLE supplementary_menu_generation_drafts (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    company_id TEXT NOT NULL CHECK (company_id <> ''),
    menu_id TEXT NOT NULL CHECK (menu_id <> ''),
    draft_version BIGINT NOT NULL CHECK (draft_version > 0),
    definition_json JSONB NOT NULL,
    provenance_json JSONB NOT NULL,
    snapshot_id TEXT NOT NULL CHECK (snapshot_id <> ''),
    funding TEXT NOT NULL CHECK (funding IN ('erpx', 'byok', 'local', 'simulation')),
    provider TEXT NOT NULL CHECK (provider <> ''),
    model TEXT NOT NULL CHECK (model <> ''),
    feature TEXT NOT NULL DEFAULT 'menu-generation' CHECK (feature = 'menu-generation'),
    created_at BIGINT NOT NULL CHECK (created_at > 0)
);
CREATE INDEX supplementary_menu_generation_drafts_menu
    ON supplementary_menu_generation_drafts (company_id, menu_id, id);
CREATE INDEX supplementary_menu_generation_drafts_company
    ON supplementary_menu_generation_drafts (company_id, created_at);
