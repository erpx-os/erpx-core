DO $$
DECLARE
  expected jsonb := jsonb_build_object(
    'id','module.ecommerce.read','label','Open ecommerce','module','ecommerce','namespace','customer',
    'availability','live','risk','normal','roles','["sales_operator","sales_manager"]'::jsonb,'conditions','[]'::jsonb
  );
BEGIN
  PERFORM 1 FROM iam_roles
  WHERE company_id='*' AND built_in AND status='active'
    AND id IN ('holding_owner','sales_manager','sales_operator')
  ORDER BY id FOR UPDATE;
  IF EXISTS (
    SELECT 1 FROM iam_permissions
    WHERE id='module.ecommerce.read' AND definition IS DISTINCT FROM expected
  ) THEN
    RAISE EXCEPTION 'ECOMMERCE_OWNER_DELEGATION_PERMISSION_DRIFT' USING ERRCODE='23514';
  END IF;
  IF NOT EXISTS (SELECT 1 FROM iam_permissions WHERE id='module.ecommerce.read')
    AND EXISTS (
      SELECT 1 FROM iam_roles
      WHERE company_id='*' AND built_in AND status='active'
        AND id IN ('holding_owner','sales_manager','sales_operator')
    ) THEN
    RAISE EXCEPTION 'ECOMMERCE_OWNER_DELEGATION_PERMISSION_MISSING' USING ERRCODE='23514';
  END IF;
  IF EXISTS (
    SELECT 1 FROM iam_roles r
    WHERE r.company_id='*' AND r.built_in AND r.status='active'
      AND r.id IN ('sales_operator','sales_manager')
      AND NOT EXISTS (
        SELECT 1 FROM iam_role_revisions v
        WHERE v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision
          AND v.permissions_json @> '["commerce.read","commerce.sales","module.ecommerce.read"]'::jsonb
      )
  ) THEN
    RAISE EXCEPTION 'ECOMMERCE_SALES_ROLE_PERMISSIONS_MISMATCH' USING ERRCODE='23514';
  END IF;
  IF EXISTS (
    SELECT 1 FROM iam_roles r
    WHERE r.company_id='*' AND r.built_in AND r.status='active' AND r.id='holding_owner'
      AND NOT EXISTS (
        SELECT 1 FROM iam_role_revisions v
        WHERE v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision
          AND v.grantable_json @> '["module.ecommerce.read"]'::jsonb
      )
      AND EXISTS (
        SELECT 1 FROM iam_role_revisions h
        WHERE h.company_id=r.company_id AND h.role_id=r.id AND h.revision>r.published_revision
      )
  ) THEN
    RAISE EXCEPTION 'ECOMMERCE_OWNER_DELEGATION_PENDING_DRAFT' USING ERRCODE='23514';
  END IF;
END $$;

WITH selected AS (
  SELECT r.company_id,r.id role_id,r.published_revision,
    v.permissions_json,v.grantable_json,v.scopes_json
  FROM iam_roles r
  JOIN iam_role_revisions v
    ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision
  WHERE r.company_id='*'
    AND r.built_in
    AND r.status='active'
    AND r.id='holding_owner'
    AND NOT v.grantable_json @> '["module.ecommerce.read"]'::jsonb
    AND NOT EXISTS (
      SELECT 1 FROM iam_role_revisions h
      WHERE h.company_id=r.company_id AND h.role_id=r.id
        AND h.revision>r.published_revision
    )
), next_revisions AS (
  INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
  SELECT company_id,role_id,published_revision+1,
    permissions_json,
    COALESCE((SELECT jsonb_agg(value ORDER BY value) FROM (
      SELECT DISTINCT jsonb_array_elements_text(grantable_json || '["module.ecommerce.read"]'::jsonb) value
    ) merged_grantable),'[]'::jsonb),
    scopes_json,'system:ecommerce-owner-delegation',floor(extract(epoch FROM clock_timestamp())*1000)::bigint
  FROM selected
  RETURNING company_id,role_id,revision
)
UPDATE iam_roles AS role
SET published_revision=next_revisions.revision
FROM next_revisions
WHERE role.company_id=next_revisions.company_id AND role.id=next_revisions.role_id
  AND role.published_revision=next_revisions.revision-1;

DO $$
BEGIN
  IF EXISTS (
    SELECT 1 FROM iam_roles r
    WHERE r.company_id='*' AND r.built_in AND r.status='active' AND r.id='holding_owner'
      AND NOT EXISTS (
        SELECT 1 FROM iam_role_revisions v
        WHERE v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision
          AND v.grantable_json @> '["module.ecommerce.read"]'::jsonb
      )
  ) THEN
    RAISE EXCEPTION 'ECOMMERCE_OWNER_DELEGATION_POSTCONDITION_FAILED' USING ERRCODE='23514';
  END IF;
END $$;
