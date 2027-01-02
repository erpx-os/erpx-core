CREATE TABLE default_workflow_selections (
    company_id TEXT NOT NULL,
    product TEXT NOT NULL CHECK (char_length(product) > 0),
    workflow TEXT NOT NULL CHECK (char_length(workflow) > 0),
    version BIGINT NOT NULL CHECK (version > 0 AND version <= 9007199254740991),
    origin TEXT NOT NULL CHECK (origin IN ('default', 'published')),
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL,
    PRIMARY KEY (company_id, product),
    CHECK (updated_at >= created_at)
);
