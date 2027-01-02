DO $$
DECLARE expected jsonb := '{"id":"workspace.query.read","label":"Query workspace records","module":"collaboration","roles":[],"conditions":["Company scope"],"risk":"normal","availability":"live","namespace":"customer","permittedScopes":["holding"]}'::jsonb;
BEGIN
  IF EXISTS (SELECT 1 FROM iam_permissions WHERE id = 'workspace.query.read' AND definition IS DISTINCT FROM expected) THEN
    RAISE EXCEPTION 'WORKSPACE_QUERY_PERMISSION_DRIFT' USING ERRCODE = '23514';
  END IF;
  INSERT INTO iam_permissions(id, definition) VALUES ('workspace.query.read', expected) ON CONFLICT(id) DO NOTHING;
END $$;
