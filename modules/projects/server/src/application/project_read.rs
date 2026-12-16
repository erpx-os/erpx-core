//! Native Projects visible-project and milestone-list read use cases.
//!
//! The repository port owns the bounded Company-scoped reads; the adapter
//! executes the real owner-or-member SQL. This layer validates the scope and
//! every stored row, and the milestone read reuses the WBS visibility gate:
//! an invisible project is `PROJECT_NOT_FOUND` before any milestone row is
//! requested. No SQL, session or fallback appears here.

use crate::domain::project_read::{
    ProjectReadScope, ProjectRow, not_found, scope_invalid, validate_project_row,
};
use crate::domain::project_wbs::{MilestoneRow, validate_milestones};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, RecordId, TimestampMillis};
use std::future::Future;
use std::pin::Pin;

pub type ProjectReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait ProjectReadRepository: Send + Sync {
    /// The owner-or-member visible project for one scope, if any.
    fn visible_project<'a>(
        &'a self,
        scope: &'a ProjectReadScope,
    ) -> ProjectReadFuture<'a, Option<ProjectRow>>;
    /// Every owner-or-member visible project in one Company, newest first.
    fn visible_projects<'a>(
        &'a self,
        company: &'a CompanyId,
        user_id: &'a str,
    ) -> ProjectReadFuture<'a, Vec<ProjectRow>>;
    /// Bounded milestone rows for one Company project, due order.
    fn milestones<'a>(
        &'a self,
        company: &'a CompanyId,
        project_id: &'a str,
    ) -> ProjectReadFuture<'a, Vec<MilestoneRow>>;
}

/// Point read: `None` is the retained not-visible outcome; the HTTP backend
/// maps it to `PROJECT_NOT_FOUND`, mirroring `getProject`.
pub async fn read_visible_project<R: ProjectReadRepository>(
    scope: &ProjectReadScope,
    repository: &R,
) -> Result<Option<ProjectRow>, BusinessError> {
    let row = repository.visible_project(scope).await?;
    if let Some(row) = &row {
        validate_project_row(row, &scope.company_id, Some(scope.project_id.as_str()))?;
    }
    Ok(row)
}

/// List read for one validated Company and user.
pub async fn read_visible_projects<R: ProjectReadRepository>(
    company_id: &str,
    user_id: &str,
    repository: &R,
) -> Result<Vec<ProjectRow>, BusinessError> {
    let company = CompanyId::new(company_id).map_err(|_| scope_invalid())?;
    let user_id = RecordId::new(user_id).map_err(|_| scope_invalid())?;
    let rows = repository
        .visible_projects(&company, user_id.as_str())
        .await?;
    for row in &rows {
        validate_project_row(row, &company, None)?;
    }
    Ok(rows)
}

/// Milestone list behind the same visibility gate as the WBS read.
pub async fn read_project_milestones<R: ProjectReadRepository>(
    scope: &ProjectReadScope,
    repository: &R,
    now: TimestampMillis,
) -> Result<Vec<MilestoneRow>, BusinessError> {
    read_visible_project(scope, repository)
        .await?
        .ok_or_else(not_found)?;
    let rows = repository
        .milestones(&scope.company_id, scope.project_id.as_str())
        .await?;
    validate_milestones(&scope.company_id, scope.project_id.as_str(), rows, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::project_read::ProjectRow;

    fn project(id: &str, updated_at: i64) -> ProjectRow {
        ProjectRow {
            id: id.into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            title: "Alpha".into(),
            description: String::new(),
            owner_user_id: "user-1".into(),
            lifecycle_status: "active".into(),
            version: 1,
            updated_at,
        }
    }

    fn milestone() -> MilestoneRow {
        MilestoneRow {
            id: "milestone-1".into(),
            company_id: "company-1".into(),
            project_id: "project-1".into(),
            parent_milestone_id: None,
            ordinal_position: 0,
            title: "First milestone".into(),
            description: String::new(),
            due_at: 5,
            owner_user_id: "user-1".into(),
            owner_name: None,
            state: "planned".into(),
            is_overdue: false,
            version: 1,
            created_by: "user-1".into(),
            completed_at: None,
            created_at: 1,
            updated_at: 2,
            depends_on_ids: Vec::new(),
            depends_on_titles: Vec::new(),
            blocked_by_titles: Vec::new(),
            blocked_by_count: 0,
        }
    }

    struct Repo {
        project: Option<ProjectRow>,
        projects: Vec<ProjectRow>,
        milestones: Vec<MilestoneRow>,
    }

    impl ProjectReadRepository for Repo {
        fn visible_project<'a>(
            &'a self,
            _: &'a ProjectReadScope,
        ) -> ProjectReadFuture<'a, Option<ProjectRow>> {
            Box::pin(async move { Ok(self.project.clone()) })
        }

        fn visible_projects<'a>(
            &'a self,
            _: &'a CompanyId,
            _: &'a str,
        ) -> ProjectReadFuture<'a, Vec<ProjectRow>> {
            Box::pin(async move { Ok(self.projects.clone()) })
        }

        fn milestones<'a>(
            &'a self,
            _: &'a CompanyId,
            _: &'a str,
        ) -> ProjectReadFuture<'a, Vec<MilestoneRow>> {
            Box::pin(async move { Ok(self.milestones.clone()) })
        }
    }

    fn repo() -> Repo {
        Repo {
            project: Some(project("project-1", 10)),
            projects: vec![project("project-2", 20), project("project-1", 10)],
            milestones: vec![],
        }
    }

    #[tokio::test]
    async fn list_returns_validated_rows_in_repository_order() {
        let rows = read_visible_projects("company-1", "user-1", &repo())
            .await
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "project-2");
    }

    #[tokio::test]
    async fn list_rejects_blank_identity() {
        assert_eq!(
            read_visible_projects("", "user-1", &repo())
                .await
                .unwrap_err()
                .code,
            "PROJECT_READ_SCOPE_INVALID"
        );
    }

    #[tokio::test]
    async fn point_read_passes_visibility_through() {
        let scope = ProjectReadScope::new("company-1", "user-1", "project-1").unwrap();
        assert!(
            read_visible_project(&scope, &repo())
                .await
                .unwrap()
                .is_some()
        );
        let hidden = Repo {
            project: None,
            ..repo()
        };
        assert!(
            read_visible_project(&scope, &hidden)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn milestones_require_a_visible_project() {
        let scope = ProjectReadScope::new("company-1", "user-1", "project-1").unwrap();
        let hidden = Repo {
            project: None,
            ..repo()
        };
        assert_eq!(
            read_project_milestones(&scope, &hidden, TimestampMillis::new(10))
                .await
                .unwrap_err()
                .code,
            "PROJECT_NOT_FOUND"
        );
    }

    #[tokio::test]
    async fn milestones_are_validated_and_overdue_recomputed() {
        let scope = ProjectReadScope::new("company-1", "user-1", "project-1").unwrap();
        let mut with_milestones = repo();
        with_milestones.milestones = vec![milestone()];
        let rows = read_project_milestones(&scope, &with_milestones, TimestampMillis::new(10))
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].is_overdue);
        assert_eq!(rows[0].blocked_by_count, 0);
    }
}
