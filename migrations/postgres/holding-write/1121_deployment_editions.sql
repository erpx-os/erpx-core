CREATE TABLE deployment_editions (
  company_id TEXT PRIMARY KEY,
  edition TEXT NOT NULL DEFAULT 'community' CHECK(edition IN ('community','enterprise')),
  version BIGINT NOT NULL DEFAULT 1,
  created_at BIGINT NOT NULL,
  updated_at BIGINT NOT NULL
);
