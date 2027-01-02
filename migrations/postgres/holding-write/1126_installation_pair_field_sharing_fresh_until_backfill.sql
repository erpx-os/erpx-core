-- Backfill fail-closed freshness deadlines on legacy field-sharing rows.
UPDATE installation_pair_field_sharing
SET fresh_until=effective_at+1,version=version+1,updated_at=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
WHERE fresh_until IS NULL OR fresh_until<=effective_at;
