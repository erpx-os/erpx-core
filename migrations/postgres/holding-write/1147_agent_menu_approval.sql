DO $$
DECLARE publish jsonb := '{"id":"agent.menu.publish","label":"Publish supplementary menus","module":"agent","roles":["holding_owner","it_admin"],"conditions":[],"risk":"privileged","availability":"live","namespace":"customer"}'::jsonb;
DECLARE approve jsonb := '{"id":"agent.menu.organization_approve","label":"Approve agent menu organization changes","module":"agent","roles":[],"conditions":["Independent approver distinct from author"],"risk":"privileged","availability":"live","namespace":"customer","permittedScopes":["holding"]}'::jsonb;
BEGIN
  IF EXISTS (SELECT 1 FROM iam_permissions WHERE id = 'agent.menu.publish' AND definition IS DISTINCT FROM publish) THEN
    RAISE EXCEPTION 'AGENT_MENU_PUBLISH_PERMISSION_DRIFT' USING ERRCODE = '23514';
  END IF;
  IF EXISTS (SELECT 1 FROM iam_permissions WHERE id = 'agent.menu.organization_approve' AND definition IS DISTINCT FROM approve) THEN
    RAISE EXCEPTION 'AGENT_MENU_ORGANIZATION_APPROVE_PERMISSION_DRIFT' USING ERRCODE = '23514';
  END IF;
  INSERT INTO iam_permissions(id, definition) VALUES ('agent.menu.publish', publish) ON CONFLICT(id) DO NOTHING;
  INSERT INTO iam_permissions(id, definition) VALUES ('agent.menu.organization_approve', approve) ON CONFLICT(id) DO NOTHING;
END $$;
