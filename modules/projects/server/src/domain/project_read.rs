//! Pure Projects visible-row facts for the staff project read routes.
//!
//! The retained TypeScript operations are the Company-scoped owner-or-member
//! visible project point/list reads (`getProject` / `listProjects` in
//! `staff-projects.ts`, executed natively by lane 27) and the milestone list
//! surfaced from the WBS read. This module owns only the row shape and the
//! stored-row validation; no SQL, HTTP or I/O appears here. Validation mirrors
//! the lane 27 visible-row projection exactly, including its title bound, so
//! a row the native owner already serves is accepted unchanged.

use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, RecordId};
use serde::Serialize;

/// One visible project row. The field set mirrors the retained `ProjectRow`
/// projection consumed by the staff detail route: no extra schema column is
/// accepted. `is_owner` and `can_write` are the server-derived viewer proof
/// for the authenticated actor bound by the read scope.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ProjectRow {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub title: String,
    pub description: String,
    pub owner_user_id: String,
    pub lifecycle_status: String,
    pub version: i64,
    pub updated_at: i64,
    pub is_owner: bool,
    pub can_write: bool,
}

/// Company, user and project identity for one point or milestone read.
/// Composition resolves the session and the selected work context; the owner
/// never accepts an unchecked caller-supplied Company.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectReadScope {
    pub company_id: CompanyId,
    pub user_id: String,
    pub project_id: RecordId,
    pub can_write_records: bool,
}

impl ProjectReadScope {
    pub fn new(company_id: &str, user_id: &str, project_id: &str) -> Result<Self, BusinessError> {
        Ok(Self {
            company_id: CompanyId::new(company_id).map_err(|_| scope_invalid())?,
            user_id: RecordId::new(user_id)
                .map_err(|_| scope_invalid())?
                .as_str()
                .to_owned(),
            project_id: RecordId::new(project_id).map_err(|_| scope_invalid())?,
            can_write_records: false,
        })
    }

    pub fn with_can_write_records(mut self, can_write_records: bool) -> Self {
        self.can_write_records = can_write_records;
        self
    }
}

pub fn viewer_proof(owner_user_id: &str, user_id: &str, can_write_records: bool) -> (bool, bool) {
    let is_owner = owner_user_id == user_id;
    (is_owner, is_owner && can_write_records)
}

pub fn scope_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECT_READ_SCOPE_INVALID",
        "Use the current Company, user and one project for this read.",
    )
}

pub fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROJECT_READ_SOURCE_INVALID",
        "The current project record is invalid.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROJECT_READ_UNAVAILABLE",
        "The current projects could not be read.",
    )
}

pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PROJECT_NOT_FOUND",
        "Project not found.",
    )
}

fn valid_identifier(value: &str) -> bool {
    RecordId::new(value).is_ok()
}

/// Validate one stored visible row against its scope. `project_id` is `Some`
/// for the point read and `None` for the list read; the Company always binds.
pub fn validate_project_row(
    row: &ProjectRow,
    company: &CompanyId,
    project_id: Option<&str>,
) -> Result<(), BusinessError> {
    if row.company_id != company.as_str()
        || project_id.is_some_and(|project| row.id != project)
        || !valid_identifier(&row.id)
        || !valid_identifier(&row.company_id)
        || !valid_identifier(&row.owner_user_id)
        || row.title.is_empty()
        || row.title.chars().count() > 200
        || row.description.chars().count() > 10_000
        || !matches!(
            row.lifecycle_status.as_str(),
            "active" | "handoff_pending" | "completed" | "cancelled"
        )
        || row.version < 1
        || row.updated_at < 0
        || row
            .branch_id
            .as_deref()
            .is_some_and(|value| !valid_identifier(value))
        || row
            .department_id
            .as_deref()
            .is_some_and(|value| !valid_identifier(value))
    {
        return Err(source_invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> ProjectRow {
        ProjectRow {
            id: "project-1".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            title: "Alpha".into(),
            description: String::new(),
            owner_user_id: "user-1".into(),
            lifecycle_status: "active".into(),
            version: 1,
            updated_at: 10,
            is_owner: false,
            can_write: false,
        }
    }

    #[test]
    fn scope_rejects_blank_identity() {
        assert!(ProjectReadScope::new("", "user-1", "project-1").is_err());
        assert!(ProjectReadScope::new("company-1", "", "project-1").is_err());
        assert!(ProjectReadScope::new("company-1", "user-1", "").is_err());
        let scope = ProjectReadScope::new("company-1", "user-1", "project-1").unwrap();
        assert_eq!(scope.project_id.as_str(), "project-1");
        assert_eq!(scope.user_id, "user-1");
    }

    #[test]
    fn row_validation_binds_company_and_project() {
        let company = CompanyId::new("company-1").unwrap();
        assert!(validate_project_row(&row(), &company, Some("project-1")).is_ok());
        assert!(validate_project_row(&row(), &company, None).is_ok());
        assert!(validate_project_row(&row(), &company, Some("project-2")).is_err());
        let other = CompanyId::new("company-2").unwrap();
        assert!(validate_project_row(&row(), &other, None).is_err());
    }

    #[test]
    fn malformed_rows_fail_closed() {
        let company = CompanyId::new("company-1").unwrap();
        let mut bad_lifecycle = row();
        bad_lifecycle.lifecycle_status = "archived".into();
        assert!(validate_project_row(&bad_lifecycle, &company, None).is_err());
        let mut empty_title = row();
        empty_title.title = String::new();
        assert!(validate_project_row(&empty_title, &company, None).is_err());
        let mut bad_version = row();
        bad_version.version = 0;
        assert!(validate_project_row(&bad_version, &company, None).is_err());
    }

    #[test]
    fn unicode_title_and_description_bounds_count_scalars() {
        let company = CompanyId::new("company-1").unwrap();
        let mut at_limit = row();
        at_limit.title = "ก".repeat(200);
        at_limit.description = "ก".repeat(10_000);
        assert!(validate_project_row(&at_limit, &company, Some("project-1")).is_ok());
        let mut long_title = row();
        long_title.title = "ก".repeat(201);
        assert!(validate_project_row(&long_title, &company, None).is_err());
        let mut long_description = row();
        long_description.description = "ก".repeat(10_001);
        assert!(validate_project_row(&long_description, &company, None).is_err());
        let mut emoji = row();
        emoji.title = "😀".repeat(200);
        assert!(validate_project_row(&emoji, &company, None).is_ok());
    }

    #[test]
    fn wire_shape_has_exact_project_keys() {
        let mut proof = row();
        proof.is_owner = true;
        proof.can_write = true;
        let value = serde_json::to_value(proof).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "id": "project-1",
                "company_id": "company-1",
                "branch_id": null,
                "department_id": null,
                "title": "Alpha",
                "description": "",
                "owner_user_id": "user-1",
                "lifecycle_status": "active",
                "version": 1,
                "updated_at": 10,
                "is_owner": true,
                "can_write": true,
            })
        );
    }

    #[test]
    fn viewer_proof_follows_owner_and_write_fact() {
        assert_eq!(viewer_proof("user-1", "user-1", true), (true, true));
        assert_eq!(viewer_proof("user-1", "user-1", false), (true, false));
        assert_eq!(viewer_proof("user-1", "user-2", true), (false, false));
        assert_eq!(viewer_proof("user-1", "user-2", false), (false, false));
        let scope = ProjectReadScope::new("company-1", "user-1", "project-1")
            .unwrap()
            .with_can_write_records(true);
        assert!(scope.can_write_records);
        assert!(
            !ProjectReadScope::new("company-1", "user-1", "project-1")
                .unwrap()
                .can_write_records
        );
    }
}
