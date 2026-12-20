INSERT INTO iam_permissions(id,definition)
SELECT 'module.talent.read',jsonb_build_object(
  'id','module.talent.read','label','Open talent','module','talent','namespace','customer',
  'availability','live','risk','normal','roles','["holding_owner","hr_admin","people_manager"]'::jsonb,
  'conditions','[]'::jsonb
)
ON CONFLICT(id) DO UPDATE SET definition=excluded.definition;

WITH grants(role_id,permissions,grantable) AS (VALUES
  ('holding_owner','["module.talent.read"]'::jsonb,'["module.talent.read"]'::jsonb),
  ('hr_admin','["module.talent.read"]'::jsonb,'[]'::jsonb),
  ('people_manager','["module.talent.read"]'::jsonb,'[]'::jsonb)
), selected AS (
  SELECT r.company_id,r.id role_id,r.published_revision,
    v.permissions_json,v.grantable_json,v.scopes_json,g.permissions,g.grantable
  FROM iam_roles r
  JOIN iam_role_revisions v
    ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision
  JOIN grants g ON g.role_id=r.id
  WHERE r.company_id='*'
), next_revisions AS (
  INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
  SELECT company_id,role_id,published_revision+1,
    COALESCE((SELECT jsonb_agg(value ORDER BY value) FROM (
      SELECT DISTINCT jsonb_array_elements_text(permissions_json || permissions) value
    ) merged_permissions),'[]'::jsonb),
    COALESCE((SELECT jsonb_agg(value ORDER BY value) FROM (
      SELECT DISTINCT jsonb_array_elements_text(grantable_json || grantable) value
    ) merged_grantable),'[]'::jsonb),
    scopes_json,'system:talent-module',floor(extract(epoch FROM clock_timestamp())*1000)::bigint
  FROM selected
  WHERE NOT permissions_json @> permissions OR NOT grantable_json @> grantable
  RETURNING company_id,role_id,revision
)
UPDATE iam_roles AS role
SET published_revision=next_revisions.revision
FROM next_revisions
WHERE role.company_id=next_revisions.company_id AND role.id=next_revisions.role_id;

UPDATE assignments
SET modules_json=(modules_json::jsonb || '["talent"]'::jsonb)::text,version=version+1
WHERE role IN ('holding_owner','hr_admin','people_manager')
  AND NOT modules_json::jsonb @> '["talent"]'::jsonb;
UPDATE active_work_contexts
SET assignment_id=NULL,assignment_version=NULL,revision=revision+1
WHERE assignment_id IN (SELECT id FROM assignments WHERE role IN ('holding_owner','hr_admin','people_manager'));
