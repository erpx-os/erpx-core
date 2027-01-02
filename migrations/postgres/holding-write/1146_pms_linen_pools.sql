BEGIN;
CREATE TABLE IF NOT EXISTS pms_linen_pools (
 item_id TEXT PRIMARY KEY REFERENCES pms_records(id),
 property_id TEXT NOT NULL REFERENCES pms_properties(id),
 fresh_units BIGINT NOT NULL DEFAULT 0 CHECK (fresh_units >= 0),
 deducted_units BIGINT NOT NULL DEFAULT 0 CHECK (deducted_units >= 0),
 legacy_deducted_units BIGINT NOT NULL CHECK (legacy_deducted_units >= 0),
 version BIGINT NOT NULL DEFAULT 1,
 updated_at BIGINT NOT NULL
);
CREATE INDEX IF NOT EXISTS pms_linen_pools_property ON pms_linen_pools(property_id);
DO $guard$
DECLARE bad BIGINT;
DECLARE drift BIGINT;
DECLARE unposted BIGINT;
BEGIN
 SELECT count(*) INTO bad
 FROM pms_records r
 WHERE r.kind = 'item' AND (r.data_json::jsonb ->> 'kind') = 'linen'
   AND NOT (
     (r.data_json::jsonb ->> 'clean') ~ '^[0-9]+$'
     AND (r.data_json::jsonb ->> 'issued') ~ '^[0-9]+$'
     AND (r.data_json::jsonb ->> 'laundry') ~ '^[0-9]+$'
     AND (r.data_json::jsonb ->> 'lost') ~ '^[0-9]+$'
   );
 IF bad > 0 THEN
   RAISE EXCEPTION 'PMS_LINEN_CUTOVER_MALFORMED items=%', bad USING ERRCODE = '23514';
 END IF;
 SELECT count(*) INTO unposted
 FROM pms_stock_moves s
 WHERE s.source_number = 'linen.issue'
   AND s.value_minor <> 0
   AND NOT EXISTS (
     SELECT 1 FROM pms_postings p
     WHERE p.property_id = s.property_id
       AND p.source_key = 'stock:' || s.id
   );
 IF unposted > 0 THEN
   RAISE EXCEPTION 'PMS_LINEN_CUTOVER_UNPOSTED_ISSUE_COST moves=%', unposted USING ERRCODE = '23514';
 END IF;
 SELECT count(*) INTO drift
 FROM pms_records r
 WHERE r.kind = 'item' AND (r.data_json::jsonb ->> 'kind') = 'linen'
   AND COALESCE(
     (SELECT sum((m.data_json::jsonb ->> 'quantity')::bigint)
      FROM pms_records m
      WHERE m.kind = 'movement' AND m.property_id = r.property_id
        AND (m.data_json::jsonb ->> 'kind') = 'linen.receive'
        AND (m.data_json::jsonb ->> 'itemId') = r.id), 0)
       * 1000
     <> -COALESCE(
     (SELECT sum(s.quantity_milli)
      FROM pms_stock_moves s
      WHERE s.property_id = r.property_id
        AND s.product_id = (r.data_json::jsonb ->> 'productId')
        AND s.warehouse_id = (r.data_json::jsonb ->> 'warehouseId')
        AND s.source_number = 'linen.receive'), 0);
 IF drift > 0 THEN
   RAISE NOTICE 'PMS_LINEN_CUTOVER_DRIFT items=% (seeded opening balances may lack movements; review before cutover)', drift;
 END IF;
END $guard$;
INSERT INTO pms_linen_pools
 (item_id, property_id, fresh_units, deducted_units, legacy_deducted_units, version, updated_at)
SELECT r.id, r.property_id, 0,
 (r.data_json::jsonb ->> 'clean')::bigint
   + (r.data_json::jsonb ->> 'issued')::bigint
   + (r.data_json::jsonb ->> 'laundry')::bigint,
 (r.data_json::jsonb ->> 'clean')::bigint
   + (r.data_json::jsonb ->> 'issued')::bigint
   + (r.data_json::jsonb ->> 'laundry')::bigint,
 1, 0
FROM pms_records r
WHERE r.kind = 'item' AND (r.data_json::jsonb ->> 'kind') = 'linen'
ON CONFLICT (item_id) DO NOTHING;
COMMIT;
