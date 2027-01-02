ALTER TABLE talent_applications ADD COLUMN interview_starts_at BIGINT, ADD COLUMN interview_ends_at BIGINT;
ALTER TABLE talent_applications ADD CONSTRAINT talent_applications_interview_window CHECK ((interview_starts_at IS NULL) = (interview_ends_at IS NULL) AND (interview_starts_at IS NULL OR interview_ends_at > interview_starts_at));
CREATE INDEX talent_application_candidate_interview ON talent_applications(company_id,candidate_id,status,interview_starts_at);
