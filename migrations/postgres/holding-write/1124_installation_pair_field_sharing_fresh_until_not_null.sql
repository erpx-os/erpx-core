-- Require every field-sharing policy to carry a concrete freshness deadline.
DO $$
DECLARE stale bigint;
BEGIN
 SELECT count(*) INTO stale FROM installation_pair_field_sharing
  WHERE fresh_until IS NULL OR fresh_until <= effective_at;
 IF stale > 0 THEN
  RAISE EXCEPTION 'installation_pair_field_sharing.fresh_until contains NULL or stale rows (% rows)',stale;
 END IF;
END $$;
DO $$
DECLARE old_constraint text;
BEGIN
 SELECT conname INTO old_constraint FROM pg_constraint
 WHERE conrelid='installation_pair_field_sharing'::regclass AND contype='c'
   AND pg_get_constraintdef(oid) LIKE '%fresh_until%IS NULL%';
 IF old_constraint IS NOT NULL THEN
  EXECUTE format('ALTER TABLE installation_pair_field_sharing DROP CONSTRAINT %I',old_constraint);
 END IF;
END $$;
ALTER TABLE installation_pair_field_sharing ALTER COLUMN fresh_until SET NOT NULL;
ALTER TABLE installation_pair_field_sharing ADD CONSTRAINT installation_pair_field_sharing_fresh_until_check CHECK (fresh_until>effective_at);
