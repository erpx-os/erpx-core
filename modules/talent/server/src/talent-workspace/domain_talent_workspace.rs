//! Portable Talent workspace read policy.
//!
//! Native successor of the retained TypeScript `createTalentWorkspace`
//! (`application/talent.ts`) over the native `talent_rd_workspace_*`
//! list reads plus the `talent_rd_recruiter_references` people read.
//! The retained composition authorized the actor, ran the four list
//! reads and returned their rows untouched with `actorId` and
//! `canReview: true`; the rows were opaque `TalentRow` maps. This
//! module narrows each read to the exact projection its registered
//! plan selects and validates those facts fail-closed, mirroring the
//! `talent_work` port: requisitions reuse the canonical
//! [`RequisitionRow`] (the plan is `SELECT *`), candidates carry only
//! the eight selected columns, applications carry the `a.*` columns
//! plus `job_title`, `candidate_name`, `candidate_status` and the `owner_eligible`
//! witness, and people carry the recruiter-reference `id`/`name` pair.
//!
//! Denial semantics differ from the work queue on purpose: the
//! retained workspace composition let authorization and owner-read
//! failures propagate to the caller, so this module validates and
//! returns errors rather than degrading to empty lists.

use crate::candidate::domain_candidate::{redact_identity, redacted_name};
use crate::requisition::domain_requisition::{RequisitionRow, valid_date};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TALENT_WORKSPACE_SOURCE_INVALID",
        "The Talent workspace source is not available.",
    )
}

/// One candidate row of the `talent_rd_workspace_candidates` plan
/// (`SELECT id,legal_name,email,phone,retention_until,status,version,
/// updated_at`). Columns the plan does not select (consent evidence,
/// privacy state, creator) are not invented here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspaceCandidateRow {
    pub id: String,
    pub legal_name: String,
    pub email: String,
    pub phone: Option<String>,
    pub retention_until: String,
    pub status: String,
    pub version: i64,
    pub updated_at: i64,
}

impl WorkspaceCandidateRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        if self.id.is_empty()
            || self.legal_name.is_empty()
            || self.email.is_empty()
            || self.phone.as_ref().is_some_and(String::is_empty)
            || !valid_date(&self.retention_until)
            || self.version < 1
            || self.updated_at < 0
            || !matches!(self.status.as_str(), "active" | "withdrawn" | "erased")
        {
            return Err(source_invalid());
        }
        Ok(())
    }

    pub fn redact_erased(&mut self) {
        redact_identity(
            &self.status.clone(),
            &self.id.clone(),
            &mut self.legal_name,
            &mut self.email,
            &mut self.phone,
        );
    }
}

/// One application row of the `talent_rd_workspace_applications`
/// plan (`SELECT a.*,r.job_title,c.legal_name candidate_name, …
/// owner_eligible`). Unlike the work plan there is no status filter,
/// so terminal statuses are valid workspace rows; `owner_eligible`
/// is the integer CASE witness decoded to a boolean.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspaceApplicationRow {
    pub id: String,
    pub company_id: String,
    pub requisition_id: String,
    pub requisition_version: i64,
    pub candidate_id: String,
    pub status: String,
    pub owner_id: String,
    pub created_by: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub job_title: String,
    pub candidate_name: String,
    pub candidate_status: String,
    pub owner_eligible: bool,
    pub interview_starts_at: Option<i64>,
    pub interview_ends_at: Option<i64>,
}

impl WorkspaceApplicationRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        let window_ok = match (self.interview_starts_at, self.interview_ends_at) {
            (None, None) => true,
            (Some(starts), Some(ends)) => starts > 0 && ends > starts,
            _ => false,
        };
        if self.id.is_empty()
            || self.company_id.is_empty()
            || self.requisition_id.is_empty()
            || self.candidate_id.is_empty()
            || self.owner_id.is_empty()
            || self.created_by.is_empty()
            || self.job_title.is_empty()
            || self.candidate_name.is_empty()
            || !matches!(
                self.candidate_status.as_str(),
                "active" | "withdrawn" | "erased"
            )
            || self.requisition_version < 1
            || self.version < 1
            || self.updated_at < 0
            || !matches!(
                self.status.as_str(),
                "applied"
                    | "interview"
                    | "selected"
                    | "offered"
                    | "accepted"
                    | "rejected"
                    | "withdrawn"
            )
            || !window_ok
        {
            return Err(source_invalid());
        }
        Ok(())
    }

    pub fn redact_erased(&mut self) {
        self.candidate_name = redacted_name(&self.candidate_status.clone(), &self.candidate_name);
    }
}

/// One recruiter-reference row of the `talent_rd_recruiter_references`
/// plan (`SELECT DISTINCT x.user_id id, COALESCE(p.legal_name,
/// x.user_id) name … ORDER BY 2`): the `people` list of the retained
/// workspace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspacePersonRow {
    pub id: String,
    pub name: String,
}

impl WorkspacePersonRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        if self.id.is_empty() || self.name.is_empty() {
            return Err(source_invalid());
        }
        Ok(())
    }
}

/// The retained `createTalentWorkspace` result, field for field:
/// the four scoped lists plus `actorId` and `canReview`. `can_review`
/// is always `true` on a constructed workspace because the only
/// construction path follows a successful reviewer authorization;
/// a denied actor receives the authorization error instead.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TalentWorkspace {
    pub requisitions: Vec<RequisitionRow>,
    pub candidates: Vec<WorkspaceCandidateRow>,
    pub applications: Vec<WorkspaceApplicationRow>,
    pub people: Vec<WorkspacePersonRow>,
    pub actor_id: String,
    pub can_review: bool,
}

impl TalentWorkspace {
    pub fn assemble(
        actor_user_id: &str,
        requisitions: Vec<RequisitionRow>,
        mut candidates: Vec<WorkspaceCandidateRow>,
        mut applications: Vec<WorkspaceApplicationRow>,
        people: Vec<WorkspacePersonRow>,
    ) -> Self {
        for candidate in &mut candidates {
            candidate.redact_erased();
        }
        for application in &mut applications {
            application.redact_erased();
        }
        Self {
            requisitions,
            candidates,
            applications,
            people,
            actor_id: actor_user_id.to_owned(),
            can_review: true,
        }
    }

    /// Every row must be a well-formed source row before the
    /// workspace reaches the caller. Requisition rows keep their
    /// canonical validation; any failure surfaces under this read's
    /// own source-invalid code so callers see one workspace error.
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        for row in &self.requisitions {
            row.validate_source().map_err(|_| source_invalid())?;
        }
        for row in &self.candidates {
            row.validate_source()?;
        }
        for row in &self.applications {
            row.validate_source()?;
        }
        for row in &self.people {
            row.validate_source()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::requisition::domain_requisition::RequisitionRow;

    fn requisition() -> RequisitionRow {
        RequisitionRow {
            id: "req-1".into(),
            company_id: "company".into(),
            branch_id: "branch-1".into(),
            department_id: None,
            job_title: "Service specialist".into(),
            openings: 2,
            target_start_date: "2030-01-15".into(),
            description: "Cover the front desk.".into(),
            status: "open".into(),
            created_by: "recruiter".into(),
            reviewed_by: None,
            version: 1,
            created_at: 100,
            updated_at: 200,
        }
    }

    fn candidate() -> WorkspaceCandidateRow {
        WorkspaceCandidateRow {
            id: "cand-1".into(),
            legal_name: "Anong Candidate".into(),
            email: "anong@example.test".into(),
            phone: None,
            retention_until: "2030-06-30".into(),
            status: "active".into(),
            version: 1,
            updated_at: 200,
        }
    }

    fn application() -> WorkspaceApplicationRow {
        WorkspaceApplicationRow {
            id: "app-1".into(),
            company_id: "company".into(),
            requisition_id: "req-1".into(),
            requisition_version: 1,
            candidate_id: "cand-1".into(),
            status: "rejected".into(),
            owner_id: "recruiter".into(),
            created_by: "recruiter".into(),
            version: 3,
            created_at: 100,
            updated_at: 300,
            job_title: "Service specialist".into(),
            candidate_name: "Anong Candidate".into(),
            candidate_status: "active".into(),
            owner_eligible: true,
            interview_starts_at: None,
            interview_ends_at: None,
        }
    }

    fn person() -> WorkspacePersonRow {
        WorkspacePersonRow {
            id: "recruiter".into(),
            name: "R Bandar".into(),
        }
    }

    #[test]
    fn assembled_workspace_pins_actor_and_review_fact() {
        let workspace = TalentWorkspace::assemble(
            "recruiter",
            vec![requisition()],
            vec![candidate()],
            vec![application()],
            vec![person()],
        );
        assert_eq!(workspace.actor_id, "recruiter");
        assert!(workspace.can_review);
        assert_eq!(workspace.requisitions.len(), 1);
        assert_eq!(workspace.candidates.len(), 1);
        assert_eq!(workspace.applications.len(), 1);
        assert_eq!(workspace.people.len(), 1);
        assert!(workspace.validate_source().is_ok());
    }

    #[test]
    fn terminal_application_statuses_are_valid_workspace_rows() {
        // The workspace plan has no status filter (unlike the work plan).
        for status in ["accepted", "rejected", "withdrawn"] {
            let mut row = application();
            row.status = status.into();
            assert!(row.validate_source().is_ok(), "{status}");
        }
        let mut row = application();
        row.status = "closed".into();
        assert_eq!(row.validate_source(), Err(source_invalid()));
    }

    #[test]
    fn malformed_rows_fail_closed() {
        let mut bad_candidate = candidate();
        bad_candidate.status = "pending".into();
        assert_eq!(bad_candidate.validate_source(), Err(source_invalid()));

        let mut bad_candidate = candidate();
        bad_candidate.retention_until = "2030-13-01".into();
        assert_eq!(bad_candidate.validate_source(), Err(source_invalid()));

        let mut bad_application = application();
        bad_application.candidate_name = String::new();
        assert_eq!(bad_application.validate_source(), Err(source_invalid()));

        let mut bad_person = person();
        bad_person.name = String::new();
        assert_eq!(bad_person.validate_source(), Err(source_invalid()));

        let mut bad_requisition = requisition();
        bad_requisition.openings = 0;
        let workspace = TalentWorkspace::assemble(
            "recruiter",
            vec![bad_requisition],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        assert_eq!(workspace.validate_source(), Err(source_invalid()));
    }

    #[test]
    fn erased_candidate_identity_is_redacted_in_candidate_and_application_rows() {
        let mut erased_candidate = candidate();
        erased_candidate.status = "erased".into();
        erased_candidate.phone = Some("+66000000000".into());
        let mut erased_application = application();
        erased_application.candidate_name = "Real Person".into();
        erased_application.candidate_status = "erased".into();
        let workspace = TalentWorkspace::assemble(
            "recruiter",
            vec![requisition()],
            vec![erased_candidate],
            vec![erased_application],
            vec![person()],
        );
        assert_eq!(
            workspace.candidates[0].legal_name,
            "Erased recruitment contact"
        );
        assert_eq!(workspace.candidates[0].email, "cand-1@erased.invalid");
        assert_eq!(workspace.candidates[0].phone, None);
        assert_eq!(workspace.candidates[0].status, "erased");
        assert_eq!(
            workspace.applications[0].candidate_name,
            "Erased recruitment contact"
        );
        assert_eq!(workspace.applications[0].candidate_id, "cand-1");
        assert_eq!(workspace.applications[0].job_title, "Service specialist");
        assert!(workspace.validate_source().is_ok());

        let workspace = TalentWorkspace::assemble(
            "recruiter",
            vec![requisition()],
            vec![candidate()],
            vec![application()],
            vec![person()],
        );
        assert_eq!(workspace.candidates[0].legal_name, "Anong Candidate");
        assert_eq!(workspace.applications[0].candidate_name, "Anong Candidate");
    }

    #[test]
    fn erased_application_redacts_without_joined_candidate_and_unknown_status_fails_closed() {
        let mut orphan = application();
        orphan.candidate_name = "Real Person".into();
        orphan.candidate_status = "erased".into();
        let workspace = TalentWorkspace::assemble(
            "recruiter",
            vec![requisition()],
            Vec::new(),
            vec![orphan],
            vec![person()],
        );
        assert_eq!(
            workspace.applications[0].candidate_name,
            "Erased recruitment contact"
        );
        assert!(workspace.validate_source().is_ok());

        let mut unknown = application();
        unknown.candidate_status = "pending".into();
        assert_eq!(unknown.validate_source(), Err(source_invalid()));
    }
}
