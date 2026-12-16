-- Native provider evidence belongs to POS. Keep the original durable request
-- separate from its verified result; never rewrite a lost request to retry it.
ALTER TABLE pos_connections
 ADD COLUMN native_profile_json TEXT CHECK(native_profile_json IS NULL OR erpx_json_valid(native_profile_json)),
 ADD COLUMN native_profile_verified_at BIGINT CHECK(native_profile_verified_at IS NULL OR native_profile_verified_at>0),
 ADD CONSTRAINT pos_native_profile_complete CHECK((native_profile_json IS NULL)=(native_profile_verified_at IS NULL)),
 ADD CONSTRAINT pos_native_profile_account CHECK(native_profile_json IS NULL OR (account_id IS NOT NULL AND jsonb_typeof(native_profile_json::jsonb)='object' AND native_profile_json::jsonb->>'accountId'=account_id));

CREATE TABLE pos_stripe_provider_results (
 job_id TEXT PRIMARY KEY REFERENCES pos_jobs(id),
 company_id TEXT NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN ('connection','checkout','payment','cancel','refund')),
 source_id TEXT NOT NULL,
 account_id TEXT NOT NULL CHECK(account_id LIKE 'acct\_%' ESCAPE '\'),
 livemode BOOLEAN NOT NULL DEFAULT false,
 provider_id TEXT NOT NULL,
 evidence_json JSONB NOT NULL CHECK(jsonb_typeof(evidence_json)='object'),
 verified_at BIGINT NOT NULL CHECK(verified_at>0)
);
CREATE INDEX pos_stripe_provider_results_source ON pos_stripe_provider_results(company_id,kind,source_id,verified_at);
CREATE FUNCTION pos_stripe_provider_result_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF TG_OP<>'INSERT' THEN
  RAISE EXCEPTION 'POS_STRIPE_PROVIDER_EVIDENCE_IMMUTABLE' USING ERRCODE='23514';
 END IF;
 IF NOT EXISTS(SELECT 1 FROM pos_jobs j WHERE j.id=NEW.job_id AND j.company_id=NEW.company_id AND j.kind LIKE 'stripe\_native\_%' ESCAPE '\') THEN
  RAISE EXCEPTION 'POS_STRIPE_PROVIDER_JOB_REQUIRED' USING ERRCODE='23514';
 END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER pos_stripe_provider_result_immutable BEFORE INSERT OR UPDATE OR DELETE ON pos_stripe_provider_results FOR EACH ROW EXECUTE FUNCTION pos_stripe_provider_result_guard();

-- Retain the exact encoded request inputs before any provider POST, including
-- a worker restart or a newer deployment. Authority/session secrets are absent.
CREATE TABLE pos_stripe_provider_requests (
 job_id TEXT NOT NULL REFERENCES pos_jobs(id),
 step TEXT NOT NULL CHECK(step IN ('create_account','onboarding_link','create_checkout','expire_checkout','create_refund')),
 company_id TEXT NOT NULL,
 api_version TEXT NOT NULL CHECK(api_version='2025-02-24.acacia'),
 request_json JSONB NOT NULL CHECK(jsonb_typeof(request_json)='object'),
 captured_at BIGINT NOT NULL CHECK(captured_at>0),
 PRIMARY KEY(job_id,step)
);
CREATE TRIGGER pos_stripe_provider_request_immutable BEFORE INSERT OR UPDATE OR DELETE ON pos_stripe_provider_requests FOR EACH ROW EXECUTE FUNCTION pos_stripe_provider_result_guard();

CREATE FUNCTION pos_native_stripe_intent_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF TG_OP='DELETE' THEN
  IF left(OLD.kind,14)='stripe_native_' THEN
   RAISE EXCEPTION 'POS_STRIPE_INTENT_IMMUTABLE' USING ERRCODE='23514';
  END IF;
  RETURN OLD;
 END IF;
 IF left(OLD.kind,14)='stripe_native_' OR left(NEW.kind,14)='stripe_native_' THEN
  IF OLD.id IS DISTINCT FROM NEW.id OR OLD.company_id IS DISTINCT FROM NEW.company_id
   OR OLD.kind IS DISTINCT FROM NEW.kind OR OLD.record_id IS DISTINCT FROM NEW.record_id
   OR OLD.payload_json IS DISTINCT FROM NEW.payload_json OR OLD.created_at IS DISTINCT FROM NEW.created_at THEN
   RAISE EXCEPTION 'POS_STRIPE_INTENT_IMMUTABLE' USING ERRCODE='23514';
  END IF;
 END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER pos_native_stripe_intent_immutable BEFORE UPDATE OR DELETE ON pos_jobs FOR EACH ROW EXECUTE FUNCTION pos_native_stripe_intent_guard();

-- Native verified refunds retain the actual Finance payout id on their source.
ALTER TABLE pos_refund_payments ADD COLUMN native_finance_payment_id TEXT REFERENCES finance_payments(id) DEFERRABLE INITIALLY DEFERRED;

-- Native events retain their authenticated envelope. Application timing alone
-- may advance after an owned recovery job has been durably queued.
ALTER TABLE pos_stripe_events ADD COLUMN native_verified BOOLEAN NOT NULL DEFAULT false;
CREATE FUNCTION guard_pos_native_stripe_event() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF OLD.native_verified THEN
  IF TG_OP='DELETE' THEN RAISE EXCEPTION 'native provider evidence is immutable'; END IF;
  IF (to_jsonb(NEW)-'applied_at') IS DISTINCT FROM (to_jsonb(OLD)-'applied_at') THEN
   RAISE EXCEPTION 'native provider evidence is immutable';
  END IF;
 END IF;
 RETURN CASE WHEN TG_OP='DELETE' THEN OLD ELSE NEW END;
END $$;
CREATE TRIGGER pos_native_stripe_event_guard BEFORE UPDATE OR DELETE ON pos_stripe_events FOR EACH ROW EXECUTE FUNCTION guard_pos_native_stripe_event();
