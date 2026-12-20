//! sqlx execution for the Projects member-roster read.
//!
//! The retained TypeScript statement selected only `user_id` and filtered by
//! project id. The native statement keeps that projection and ordering, reads
//! from `staff_projects` with a left join to its members so the project owner
//! is present even when the roster is empty, and scopes by Company, so a
//! roster can never cross the selected Company. No caller supplies SQL or a
//! relation name.

use crate::application::project_members::{ProjectMemberFuture, ProjectMemberRepository};
use crate::domain::project_members::{ProjectMemberRoster, ProjectMemberScope, unavailable};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use sqlx::Row;

const MEMBERS_SQL: &str = "SELECT m.user_id,p.owner_user_id FROM staff_projects p \
     LEFT JOIN staff_project_members m ON m.project_id=p.id \
     WHERE p.company_id=$1 AND p.id=$2 ORDER BY m.user_id";

pub struct PgProjectMembers {
    pool: DatabasePool,
}

impl PgProjectMembers {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ProjectMemberRepository for PgProjectMembers {
    fn roster<'a>(
        &'a self,
        scope: &'a ProjectMemberScope,
    ) -> ProjectMemberFuture<'a, ProjectMemberRoster> {
        Box::pin(async move {
            let rows = sqlx::query(MEMBERS_SQL)
                .bind(scope.company_id.as_str())
                .bind(scope.project_id.as_str())
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut user_ids = Vec::with_capacity(rows.len());
            let mut owner_user_id = None;
            for row in &rows {
                let user_id: Option<String> =
                    row.try_get("user_id").map_err(|_| unavailable())?;
                if let Some(user_id) = user_id {
                    user_ids.push(user_id);
                }
                if owner_user_id.is_none() {
                    owner_user_id = row.try_get("owner_user_id").map_err(|_| unavailable())?;
                }
            }
            Ok(ProjectMemberRoster {
                user_ids,
                owner_user_id,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_is_a_bounded_company_scoped_read() {
        let upper = MEMBERS_SQL.to_ascii_uppercase();
        assert!(upper.starts_with("SELECT"));
        assert!(upper.contains("LEFT JOIN STAFF_PROJECT_MEMBERS"));
        assert!(upper.contains("M.PROJECT_ID=P.ID"));
        assert!(upper.contains("P.COMPANY_ID=$1"));
        assert!(upper.contains("P.ID=$2"));
        assert!(upper.contains("ORDER BY M.USER_ID"));
        assert!(!upper.contains("INSERT"));
        assert!(!upper.contains("UPDATE "));
        assert!(!upper.contains("DELETE"));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("SELECT *"));
        assert_eq!(upper.matches('$').count(), 2);
    }
}
