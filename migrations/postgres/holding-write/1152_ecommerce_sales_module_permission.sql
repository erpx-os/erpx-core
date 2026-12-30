INSERT INTO iam_permissions(id,definition)
SELECT 'module.ecommerce.read',jsonb_build_object(
  'id','module.ecommerce.read','label','Open ecommerce','module','ecommerce','namespace','customer',
  'availability','live','risk','normal','roles','["sales_operator","sales_manager"]'::jsonb,
  'conditions','[]'::jsonb
)
ON CONFLICT(id) DO NOTHING;

WITH selected AS (
  SELECT r.company_id,r.id role_id,r.published_revision,
    v.permissions_json,v.grantable_json,v.scopes_json
  FROM iam_roles r
  JOIN iam_role_revisions v
    ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision
  WHERE r.company_id='*'
    AND r.built_in
    AND r.status='active'
    AND r.id IN ('sales_operator','sales_manager')
    AND v.permissions_json @> '["commerce.read","commerce.sales"]'::jsonb
    AND NOT v.permissions_json @> '["module.ecommerce.read"]'::jsonb
    AND NOT EXISTS (
      SELECT 1 FROM iam_role_revisions h
      WHERE h.company_id=r.company_id AND h.role_id=r.id
        AND h.permissions_json @> '["module.ecommerce.read"]'::jsonb
    )
), next_revisions AS (
  INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
  SELECT company_id,role_id,published_revision+1,
    COALESCE((SELECT jsonb_agg(value ORDER BY value) FROM (
      SELECT DISTINCT jsonb_array_elements_text(permissions_json || '["module.ecommerce.read"]'::jsonb) value
    ) merged_permissions),'[]'::jsonb),
    grantable_json,
    scopes_json,'system:ecommerce-sales-module',floor(extract(epoch FROM clock_timestamp())*1000)::bigint
  FROM selected
  RETURNING company_id,role_id,revision
)
UPDATE iam_roles AS role
SET published_revision=next_revisions.revision
FROM next_revisions
WHERE role.company_id=next_revisions.company_id AND role.id=next_revisions.role_id;

WITH changed AS (
  UPDATE assignments AS assignment
  SET modules_json=(assignment.modules_json::jsonb || '["ecommerce"]'::jsonb)::text,
    version=assignment.version+1
  WHERE assignment.role IN ('sales_operator','sales_manager')
    AND assignment.revoked_at IS NULL
    AND assignment.parent_id IS NULL
    AND assignment.source NOT IN ('policy','emergency')
    AND assignment.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND assignment.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND NOT assignment.modules_json::jsonb @> '["ecommerce"]'::jsonb
    AND EXISTS (
      SELECT 1 FROM iam_roles r
      JOIN iam_role_revisions v
        ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision
      WHERE r.company_id='*'
        AND r.built_in
        AND r.status='active'
        AND r.id=assignment.role
        AND v.permissions_json @> '["module.ecommerce.read"]'::jsonb
        AND v.permissions_json @> '["commerce.read","commerce.sales"]'::jsonb
    )
    AND NOT EXISTS (
      SELECT 1 FROM iam_roles tenant_role
      WHERE tenant_role.company_id=assignment.company_id
        AND tenant_role.id=assignment.role
    )
    AND (
      (assignment.role='sales_operator' AND assignment.modules_json::jsonb @> '["sales","crm","customer_360","inventory","support"]'::jsonb
        AND '["sales","crm","customer_360","inventory","support"]'::jsonb @> assignment.modules_json::jsonb)
      OR (assignment.role='sales_manager' AND assignment.modules_json::jsonb @> '["sales","crm","customer_360","customer_authority","inventory","support","marketing"]'::jsonb
        AND '["sales","crm","customer_360","customer_authority","inventory","support","marketing"]'::jsonb @> assignment.modules_json::jsonb)
      OR (assignment.role='sales_manager' AND assignment.modules_json::jsonb @> '["sales","crm","customer_360","inventory","support","marketing"]'::jsonb
        AND '["sales","crm","customer_360","inventory","support","marketing"]'::jsonb @> assignment.modules_json::jsonb)
    )
  RETURNING assignment.id
)
UPDATE active_work_contexts
SET assignment_id=NULL,assignment_version=NULL,revision=revision+1
WHERE assignment_id IN (SELECT id FROM changed);
