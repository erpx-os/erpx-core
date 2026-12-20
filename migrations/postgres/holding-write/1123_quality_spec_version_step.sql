-- Admit a pure version bookkeeping step on active specifications.
DROP TRIGGER quality_spec_guard ON inventory_quality_specs;
CREATE OR REPLACE FUNCTION quality_spec_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF TG_OP='DELETE' THEN RAISE EXCEPTION 'QUALITY_SPEC_IMMUTABLE' USING ERRCODE='23514'; END IF;
 IF OLD.status IN ('active','superseded','cancelled') AND NEW IS DISTINCT FROM OLD AND NOT (OLD.status='active' AND NEW.status='superseded' AND NEW.version=OLD.version+1) AND NOT (OLD.status='active' AND NEW.status='active' AND NEW.version=OLD.version+1 AND NEW.id IS NOT DISTINCT FROM OLD.id AND NEW.company_id IS NOT DISTINCT FROM OLD.company_id AND NEW.product_id IS NOT DISTINCT FROM OLD.product_id AND NEW.name IS NOT DISTINCT FROM OLD.name AND NEW.status IS NOT DISTINCT FROM OLD.status AND NEW.created_by IS NOT DISTINCT FROM OLD.created_by AND NEW.approved_by IS NOT DISTINCT FROM OLD.approved_by AND NEW.approval_reason IS NOT DISTINCT FROM OLD.approval_reason AND NEW.created_at IS NOT DISTINCT FROM OLD.created_at AND NEW.activated_at IS NOT DISTINCT FROM OLD.activated_at) THEN
  RAISE EXCEPTION 'QUALITY_SPEC_IMMUTABLE' USING ERRCODE='23514';
 END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER quality_spec_guard BEFORE UPDATE OR DELETE ON inventory_quality_specs FOR EACH ROW EXECUTE FUNCTION quality_spec_guard();
