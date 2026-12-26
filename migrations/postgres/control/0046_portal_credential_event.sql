-- The native portal signup records its credential audit
-- event in native_account_credential_events. Extend the action CHECK from
-- 0045 with that single action; existing actions and rows are unchanged.
DO $$
BEGIN
  IF to_regclass('public.native_account_credential_events') IS NULL THEN
    RAISE EXCEPTION '0046 requires table native_account_credential_events';
  END IF;
END $$;
ALTER TABLE native_account_credential_events
  DROP CONSTRAINT native_account_credential_events_action_check;
ALTER TABLE native_account_credential_events
  ADD CONSTRAINT native_account_credential_events_action_check
  CHECK (action IN ('verification_requested', 'email_verified', 'reset_requested', 'password_reset', 'password_changed', 'invitation_credential_created', 'first_admin_created', 'portal_credential_created'));
