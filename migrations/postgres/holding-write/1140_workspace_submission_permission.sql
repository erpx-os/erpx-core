DO $$
DECLARE expected jsonb := '{"id":"workspace.submission.write","label":"Submit workspace forms","module":"collaboration","roles":[],"conditions":["Company scope"],"risk":"privileged","availability":"live","namespace":"customer","permittedScopes":["holding"]}'::jsonb;
BEGIN
  IF EXISTS (SELECT 1 FROM iam_permissions WHERE id = 'workspace.submission.write' AND definition IS DISTINCT FROM expected) THEN
    RAISE EXCEPTION 'WORKSPACE_SUBMISSION_PERMISSION_DRIFT' USING ERRCODE = '23514';
  END IF;
  INSERT INTO iam_permissions(id, definition) VALUES ('workspace.submission.write', expected) ON CONFLICT(id) DO NOTHING;
END $$;
