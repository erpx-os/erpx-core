DO $$
DECLARE
  spec RECORD;
  matched_name TEXT;
  matched_def TEXT;
  matched_count INT;
  expected_before TEXT;
  expected_after TEXT;
  list_text TEXT;
BEGIN
  FOR spec IN
    SELECT * FROM (VALUES
      ('billing_usage_meters', 'funding_source', 'billing_usage_meters_funding_source_check',
       ARRAY['erpx','byok','simulation','unknown'], ARRAY['erpx','byok','simulation','unknown','local']),
      ('billing_usage_meters', 'pricing_status', 'billing_usage_meters_pricing_status_check',
       ARRAY['byok','simulation','unpriced'], ARRAY['byok','simulation','unpriced','local'])
    ) AS s(tbl, col, cname, before_vals, after_vals)
  LOOP
    SELECT 'CHECK((' || spec.col || '=ANY(ARRAY[' || string_agg(quote_literal(v) || '::text', ',' ORDER BY ord) || '])))'
      INTO expected_before FROM unnest(spec.before_vals) WITH ORDINALITY AS u(v, ord);
    SELECT 'CHECK((' || spec.col || '=ANY(ARRAY[' || string_agg(quote_literal(v) || '::text', ',' ORDER BY ord) || '])))'
      INTO expected_after FROM unnest(spec.after_vals) WITH ORDINALITY AS u(v, ord);
    SELECT count(*), min(c.conname), min(regexp_replace(pg_get_constraintdef(c.oid), '[[:space:]]+', '', 'g'))
      INTO matched_count, matched_name, matched_def
    FROM pg_constraint c
    WHERE c.conrelid = spec.tbl::regclass AND c.contype = 'c' AND c.convalidated
      AND regexp_replace(pg_get_constraintdef(c.oid), '[[:space:]]+', '', 'g') IN (expected_before, expected_after);
    IF matched_count <> 1 OR (matched_def = expected_after AND matched_name <> spec.cname) THEN
      RAISE EXCEPTION 'LOCAL_AI_USAGE_CONSTRAINT_MISMATCH:%:%:%', spec.tbl, spec.col, matched_count;
    END IF;
    IF matched_def = expected_after THEN
      CONTINUE;
    END IF;
    SELECT string_agg(quote_literal(v), ',' ORDER BY ord) INTO list_text
      FROM unnest(spec.after_vals) WITH ORDINALITY AS u(v, ord);
    EXECUTE format('ALTER TABLE %I DROP CONSTRAINT %I', spec.tbl, matched_name);
    EXECUTE format('ALTER TABLE %I ADD CONSTRAINT %I CHECK (%I IN (%s))', spec.tbl, spec.cname, spec.col, list_text);
  END LOOP;
END $$;
