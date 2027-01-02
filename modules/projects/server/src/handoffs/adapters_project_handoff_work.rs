//! PostgreSQL adapter for the Projects handoff work-rows read.
//!
//! Executes the existing lane 27 `HANDOFF_WORK` owner statement on the
//! caller's own connection via
//! `PgProjectActualsRead::selected_handoff_work` — the same statement the
//! retained TypeScript `handoffWork` repository ran through the native
//! lane 27 client. No SQL is duplicated here: the Company,
//! recipient-or-preparer (`iam_same_person`) and project owner-or-member
//! predicates, the `COALESCE(decided_at, prepared_at) DESC` order and the
//! 200-row bound all stay in the one existing plan. The caller owns the
//! Holding transaction; this adapter never opens, locks or commits one
//! and never reads another owner's tables.

use crate::native_lane_27::{
    HandoffScope, HandoffWorkRow, PgProjectActualsRead,
};
use crate::handoffs::application_project_handoff_work::{
    ProjectHandoffWorkFuture, ProjectHandoffWorkRead,
};
use crate::handoffs::domain_project_handoff_work::{
    ProjectHandoffWorkActor, ProjectHandoffWorkRow,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

/// Field-for-field mapping from the lane 27 row to the public domain row;
/// no fact is dropped or invented.
fn from_lane27(row: HandoffWorkRow) -> ProjectHandoffWorkRow {
    ProjectHandoffWorkRow {
        id: row.id,
        version: row.version,
        project_id: row.project_id,
        recipient_id: row.recipient_id,
        prepared_by: row.prepared_by,
        status: row.status,
        prepared_at: row.prepared_at,
        decided_at: row.decided_at,
        title: row.title,
        lifecycle_status: row.lifecycle_status,
    }
}

/// PostgreSQL adapter for the handoff work-rows read, bound to the
/// caller's connection. See the module docs for the binding contract.
pub struct PgProjectHandoffWork<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgProjectHandoffWork<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn rows(
        &mut self,
        actor: &ProjectHandoffWorkActor,
    ) -> Result<Vec<ProjectHandoffWorkRow>, BusinessError> {
        let scope = HandoffScope {
            company: actor.company_id.clone(),
            user: actor.user_id.clone(),
            project: String::new(),
            handoff: String::new(),
        };
        let rows =
            PgProjectActualsRead::selected_handoff_work(&mut *self.connection, &scope).await?;
        Ok(rows.into_iter().map(from_lane27).collect())
    }
}

impl ProjectHandoffWorkRead for PgProjectHandoffWork<'_> {
    fn work_rows<'a>(
        &'a mut self,
        actor: &'a ProjectHandoffWorkActor,
    ) -> ProjectHandoffWorkFuture<'a, Vec<ProjectHandoffWorkRow>> {
        Box::pin(async move { self.rows(actor).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lane27() -> HandoffWorkRow {
        HandoffWorkRow {
            id: "handoff-1".into(),
            version: 2,
            project_id: "project-1".into(),
            recipient_id: "head".into(),
            prepared_by: "owner".into(),
            status: "pending".into(),
            prepared_at: 100,
            decided_at: None,
            title: "Project Alpha".into(),
            lifecycle_status: "handoff_pending".into(),
        }
    }

    #[test]
    fn lane27_row_maps_field_for_field_to_the_domain_row() {
        let mapped = from_lane27(lane27());
        assert_eq!(
            mapped,
            ProjectHandoffWorkRow {
                id: "handoff-1".into(),
                version: 2,
                project_id: "project-1".into(),
                recipient_id: "head".into(),
                prepared_by: "owner".into(),
                status: "pending".into(),
                prepared_at: 100,
                decided_at: None,
                title: "Project Alpha".into(),
                lifecycle_status: "handoff_pending".into(),
            }
        );
        assert!(mapped.validate_source().is_ok());
    }
}
