//! sqlx execution for the Projects visible-project and milestone-list reads.
//!
//! The point/list statements are the retained lane 27 owner-or-member
//! visible-row heads (`p.id=$1`/`p.company_id=$1`, owner or member, newest
//! first) moved to the browser read paths; the milestone statement is the
//! retained WBS milestone query with its dependency lateral join and 1001-row
//! bound probe. Every statement is read-only and Company-scoped; no caller
//! supplies SQL or a relation name.

use crate::read::application_project_read::{ProjectReadFuture, ProjectReadRepository};
use crate::read::domain_project_read::{ProjectReadScope, ProjectRow, source_invalid, unavailable};
use crate::wbs::domain_project_wbs::MilestoneRow;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use sqlx::Row;

const VISIBLE_PROJECT: &str = "SELECT p.id,p.company_id,p.branch_id,p.department_id,p.title,p.description,p.owner_user_id,p.lifecycle_status,p.version,p.updated_at,iam_same_person(p.owner_user_id,$3,p.company_id) AS is_owner \
     FROM staff_projects p WHERE p.id=$1 AND p.company_id=$2 \
       AND (iam_same_person(p.owner_user_id,$3,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND iam_same_person(m.user_id,$4,p.company_id)))";

const VISIBLE_PROJECTS: &str = "SELECT p.id,p.company_id,p.branch_id,p.department_id,p.title,p.description,p.owner_user_id,p.lifecycle_status,p.version,p.updated_at,iam_same_person(p.owner_user_id,$2,p.company_id) AS is_owner \
     FROM staff_projects p WHERE p.company_id=$1 \
       AND (iam_same_person(p.owner_user_id,$2,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND iam_same_person(m.user_id,$3,p.company_id))) \
     ORDER BY p.updated_at DESC";

const MILESTONES: &str = "SELECT m.id,m.company_id,m.project_id,m.parent_milestone_id,\
     m.ordinal_position::bigint AS ordinal_position,m.title,m.description,m.due_at,\
     m.owner_user_id,COALESCE(p.legal_name,m.owner_user_id) AS owner_name,m.state,\
     (m.state IN ('planned','in_progress') AND \
     m.due_at<floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AS is_overdue,\
     m.version,m.created_by,m.completed_at,m.created_at,\
     m.updated_at,\
     COALESCE(dep.depends_on_ids,'[]'::jsonb)::text AS depends_on_ids,\
     COALESCE(dep.depends_on_titles,'[]'::jsonb)::text AS depends_on_titles,\
     COALESCE(dep.blocked_by_titles,'[]'::jsonb)::text AS blocked_by_titles \
     FROM staff_project_milestones m \
     LEFT JOIN hr_people p ON p.company_id=m.company_id AND p.user_id=m.owner_user_id \
     AND p.merged_into_id IS NULL \
     LEFT JOIN LATERAL (\
       SELECT jsonb_agg(predecessor.id ORDER BY predecessor.due_at,predecessor.title) AS depends_on_ids,\
              jsonb_agg(predecessor.title ORDER BY predecessor.due_at,predecessor.title) AS depends_on_titles,\
              jsonb_agg(predecessor.title ORDER BY predecessor.due_at,predecessor.title) \
                FILTER (WHERE predecessor.state<>'completed') AS blocked_by_titles \
       FROM staff_project_milestone_dependencies dependency \
       JOIN staff_project_milestones predecessor \
         ON predecessor.id=dependency.predecessor_milestone_id \
        AND predecessor.company_id=dependency.company_id \
        AND predecessor.project_id=dependency.project_id \
       WHERE dependency.company_id=m.company_id AND dependency.project_id=m.project_id \
         AND dependency.successor_milestone_id=m.id\
     ) dep ON true \
     WHERE m.company_id=$1 AND m.project_id=$2 ORDER BY m.due_at,m.id LIMIT 1001";

pub struct PgProjectRead {
    pool: DatabasePool,
}

impl PgProjectRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn project_row(row: &sqlx::postgres::PgRow) -> Result<ProjectRow, BusinessError> {
    Ok(ProjectRow {
        id: row.try_get("id").map_err(|_| unavailable())?,
        company_id: row.try_get("company_id").map_err(|_| unavailable())?,
        branch_id: row.try_get("branch_id").map_err(|_| unavailable())?,
        department_id: row.try_get("department_id").map_err(|_| unavailable())?,
        title: row.try_get("title").map_err(|_| unavailable())?,
        description: row.try_get("description").map_err(|_| unavailable())?,
        owner_user_id: row.try_get("owner_user_id").map_err(|_| unavailable())?,
        lifecycle_status: row.try_get("lifecycle_status").map_err(|_| unavailable())?,
        version: row.try_get("version").map_err(|_| unavailable())?,
        updated_at: row.try_get("updated_at").map_err(|_| unavailable())?,
        is_owner: row.try_get("is_owner").map_err(|_| unavailable())?,
        can_write: false,
    })
}

fn text_array(value: String) -> Result<Vec<String>, BusinessError> {
    serde_json::from_str(&value).map_err(|_| source_invalid())
}

impl ProjectReadRepository for PgProjectRead {
    fn visible_project<'a>(
        &'a self,
        scope: &'a ProjectReadScope,
    ) -> ProjectReadFuture<'a, Option<ProjectRow>> {
        Box::pin(async move {
            let row = sqlx::query(VISIBLE_PROJECT)
                .bind(scope.project_id.as_str())
                .bind(scope.company_id.as_str())
                .bind(scope.user_id.as_str())
                .bind(scope.user_id.as_str())
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref().map(project_row).transpose()
        })
    }

    fn visible_projects<'a>(
        &'a self,
        company: &'a CompanyId,
        user_id: &'a str,
    ) -> ProjectReadFuture<'a, Vec<ProjectRow>> {
        Box::pin(async move {
            let rows = sqlx::query(VISIBLE_PROJECTS)
                .bind(company.as_str())
                .bind(user_id)
                .bind(user_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter().map(project_row).collect()
        })
    }

    fn milestones<'a>(
        &'a self,
        company: &'a CompanyId,
        project_id: &'a str,
    ) -> ProjectReadFuture<'a, Vec<MilestoneRow>> {
        Box::pin(async move {
            let rows = sqlx::query(MILESTONES)
                .bind(company.as_str())
                .bind(project_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter()
                .map(|row| {
                    let blocked_by_titles = text_array(
                        row.try_get::<String, _>("blocked_by_titles")
                            .map_err(|_| unavailable())?,
                    )?;
                    Ok(MilestoneRow {
                        id: row.try_get("id").map_err(|_| unavailable())?,
                        company_id: row.try_get("company_id").map_err(|_| unavailable())?,
                        project_id: row.try_get("project_id").map_err(|_| unavailable())?,
                        parent_milestone_id: row
                            .try_get("parent_milestone_id")
                            .map_err(|_| unavailable())?,
                        ordinal_position: row
                            .try_get("ordinal_position")
                            .map_err(|_| unavailable())?,
                        title: row.try_get("title").map_err(|_| unavailable())?,
                        description: row.try_get("description").map_err(|_| unavailable())?,
                        due_at: row.try_get("due_at").map_err(|_| unavailable())?,
                        owner_user_id: row.try_get("owner_user_id").map_err(|_| unavailable())?,
                        owner_name: row.try_get("owner_name").map_err(|_| unavailable())?,
                        state: row.try_get("state").map_err(|_| unavailable())?,
                        is_overdue: row.try_get("is_overdue").map_err(|_| unavailable())?,
                        version: row.try_get("version").map_err(|_| unavailable())?,
                        created_by: row.try_get("created_by").map_err(|_| unavailable())?,
                        completed_at: row.try_get("completed_at").map_err(|_| unavailable())?,
                        created_at: row.try_get("created_at").map_err(|_| unavailable())?,
                        updated_at: row.try_get("updated_at").map_err(|_| unavailable())?,
                        depends_on_ids: text_array(
                            row.try_get::<String, _>("depends_on_ids")
                                .map_err(|_| unavailable())?,
                        )?,
                        depends_on_titles: text_array(
                            row.try_get::<String, _>("depends_on_titles")
                                .map_err(|_| unavailable())?,
                        )?,
                        blocked_by_count: blocked_by_titles.len() as i64,
                        blocked_by_titles,
                    })
                })
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_statements_keep_owner_member_scope_and_bind_order() {
        assert!(VISIBLE_PROJECT.contains("p.id=$1 AND p.company_id=$2"));
        assert!(VISIBLE_PROJECT.contains("iam_same_person(p.owner_user_id,$3,p.company_id)"));
        assert!(VISIBLE_PROJECT.contains("iam_same_person(m.user_id,$4,p.company_id)"));
        assert!(VISIBLE_PROJECT.contains("AS is_owner"));
        assert!(!VISIBLE_PROJECT.contains("$5"));
        assert!(VISIBLE_PROJECTS.contains("p.company_id=$1"));
        assert!(VISIBLE_PROJECTS.contains("iam_same_person(p.owner_user_id,$2,p.company_id)"));
        assert!(VISIBLE_PROJECTS.contains("iam_same_person(m.user_id,$3,p.company_id)"));
        assert!(VISIBLE_PROJECTS.contains("AS is_owner"));
        assert!(!VISIBLE_PROJECTS.contains("$4"));
        assert!(VISIBLE_PROJECTS.ends_with("ORDER BY p.updated_at DESC"));
    }

    #[test]
    fn milestone_statement_is_the_bounded_wbs_query() {
        assert!(MILESTONES.contains("FROM staff_project_milestone_dependencies dependency"));
        assert!(MILESTONES.contains("WHERE m.company_id=$1 AND m.project_id=$2"));
        assert!(MILESTONES.ends_with("ORDER BY m.due_at,m.id LIMIT 1001"));
        assert_eq!(MILESTONES.matches('$').count(), 2);
    }

    #[test]
    fn statements_are_bounded_company_scoped_reads() {
        for sql in [VISIBLE_PROJECT, VISIBLE_PROJECTS, MILESTONES] {
            let upper = sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"));
            assert!(!upper.contains("INSERT"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("SELECT *"));
        }
    }
}
