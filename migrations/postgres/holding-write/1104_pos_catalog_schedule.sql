-- Company profiles resolve for every catalogue variant in the caller's native
-- transaction. Existing catalogues retain unrestricted schedules.
ALTER TABLE pos_catalog ADD COLUMN schedule_json TEXT NOT NULL DEFAULT '{}'
    CHECK (octet_length(schedule_json) <= 8192 AND jsonb_typeof(schedule_json::jsonb) = 'object');
ALTER TABLE pos_settings ADD COLUMN catalogue_schedules_json TEXT NOT NULL DEFAULT '{}'
    CHECK (octet_length(catalogue_schedules_json) <= 32768 AND jsonb_typeof(catalogue_schedules_json::jsonb) = 'object');
