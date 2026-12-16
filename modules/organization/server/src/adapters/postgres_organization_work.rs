//! PostgreSQL adapter for the native Organization-change work read.
//!
//! Owner-local Rust port of the retained TypeScript adapter
//! (`adapters/organization-work.ts`). The caller owns the Holding
//! transaction; this adapter runs only the two Company-keyed SELECTs
//! already landed in the registry plan (`org_work_read_change_exists`,
//! `org_work_read_changes` in `organization_owner_write.rs`) plus the
//! expanded fresh-assignment predicate the retained adapter reached
//! through Identity (`pc_organization_change_assignment_active`:
//! a Holding, non-revoked assignment whose role allows
//! `organization.manage`, with the Company node active). No row is
//! read before the application gate admits the actor.
use crate::application::organization_work::{
    OrganizationWorkActor, OrganizationWorkFuture, OrganizationWorkRepository,
    can_read_organization_changes, organization_change_notification_target, organization_change_work,
};
use crate::domain::organization_nodes::{NodeChangeAction, NodeChangeState, NodeLifecycleKind};
use crate::domain::organization_work::{OrganizationChangeWorkItem, OrganizationChangeWorkRow};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};

type Error = PgTransactionError<BusinessError>;

const EXISTS_SQL: &str =
    "SELECT 1 FROM organization_node_changes WHERE id=$1 AND company_id=$2";

/// Same statement as the landed `org_work_read_changes` registry kind,
/// with positional parameters: `iam_same_person(actor)`, Company,
/// `requested_by=actor`, `reviewed_by=actor`.
const CHANGES_SQL: &str = "SELECT c.id,c.company_id,c.action,c.node_kind,c.display_name,c.state,c.requested_by,c.reason,c.review_reason,c.updated_at,iam_same_person(c.requested_by,$1,c.company_id) same_requester FROM organization_node_changes c WHERE c.company_id=$2 AND (c.requested_by=$3 OR c.state='submitted' OR c.reviewed_by=$4) ORDER BY c.updated_at DESC,c.id";

/// Expanded `pc_organization_change_assignment_active` predicate,
/// verbatim in the in-crate style (assignments subquery-free join over
/// the org-owned nodes projection).
const FRESH_ASSIGNMENT_SQL: &str = "SELECT 1 FROM assignments a JOIN (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) c ON c.id=a.company_id AND c.status='active' WHERE a.id=$1 AND a.user_id=$2 AND a.company_id=$3 AND a.role=$4 AND a.scope_kind='holding' AND a.revoked_at IS NULL AND iam_role_allows(a.role,a.company_id,'organization.manage') AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_CHANGE_WORK_UNAVAILABLE",
        "The Organization change work rows are unavailable.",
    )
}

fn transaction_required() -> Error {
    PersistenceError::new("ORGANIZATION_CHANGE_WORK_TRANSACTION_REQUIRED").into()
}

fn change_row(row: &PgRow) -> Result<OrganizationChangeWorkRow, Error> {
    let err = || Error::from(unavailable());
    let action: String = row.try_get("action").map_err(|_| err())?;
    let node_kind: String = row.try_get("node_kind").map_err(|_| err())?;
    let state: String = row.try_get("state").map_err(|_| err())?;
    Ok(OrganizationChangeWorkRow {
        id: row.try_get("id").map_err(|_| err())?,
        company_id: row.try_get("company_id").map_err(|_| err())?,
        action: NodeChangeAction::parse(&action).ok_or_else(err)?,
        node_kind: NodeLifecycleKind::parse(&node_kind).ok_or_else(err)?,
        display_name: row.try_get("display_name").map_err(|_| err())?,
        state: NodeChangeState::parse(&state).ok_or_else(err)?,
        requested_by: row.try_get("requested_by").map_err(|_| err())?,
        reason: row.try_get("reason").map_err(|_| err())?,
        review_reason: row.try_get("review_reason").map_err(|_| err())?,
        updated_at: row.try_get("updated_at").map_err(|_| err())?,
        same_requester: row.try_get("same_requester").map_err(|_| err())?,
    })
}

pub struct PgOrganizationWork<'c> {
    connection: &'c mut PgConnection,
    actor: OrganizationWorkActor,
    assignment_id: String,
    role: String,
}

impl<'c> PgOrganizationWork<'c> {
    pub fn new(
        connection: &'c mut PgConnection,
        actor: OrganizationWorkActor,
        assignment_id: String,
        role: String,
    ) -> Self {
        Self {
            connection,
            actor,
            assignment_id,
            role,
        }
    }

    fn transaction(&self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(transaction_required());
        }
        Ok(())
    }

    pub async fn can_read(&mut self) -> Result<bool, Error> {
        let actor = self.actor.clone();
        can_read_organization_changes(self, &actor).await
    }

    pub async fn notification_target(&mut self, id: &str) -> Result<Option<String>, Error> {
        let actor = self.actor.clone();
        organization_change_notification_target(self, &actor, id).await
    }

    pub async fn work(&mut self) -> Result<Vec<OrganizationChangeWorkItem>, Error> {
        let actor = self.actor.clone();
        organization_change_work(self, &actor).await
    }
}

impl OrganizationWorkRepository for PgOrganizationWork<'_> {
    type Error = Error;

    fn fresh_assignment<'a>(&'a mut self) -> OrganizationWorkFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.transaction()?;
            let row = sqlx::query_scalar::<_, i32>(FRESH_ASSIGNMENT_SQL)
                .bind(self.assignment_id.as_str())
                .bind(self.actor.user_id.as_str())
                .bind(self.actor.company_id.as_str())
                .bind(self.role.as_str())
                .fetch_optional(&mut *self.connection)
                .await?;
            Ok(row.is_some())
        })
    }

    fn change_exists<'a>(
        &'a mut self,
        id: &'a str,
    ) -> OrganizationWorkFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.transaction()?;
            let row = sqlx::query_scalar::<_, i32>(EXISTS_SQL)
                .bind(id)
                .bind(self.actor.company_id.as_str())
                .fetch_optional(&mut *self.connection)
                .await?;
            Ok(row.is_some())
        })
    }

    fn change_rows<'a>(
        &'a mut self,
    ) -> OrganizationWorkFuture<'a, Vec<OrganizationChangeWorkRow>, Self::Error> {
        Box::pin(async move {
            self.transaction()?;
            let rows = sqlx::query(CHANGES_SQL)
                .bind(self.actor.user_id.as_str())
                .bind(self.actor.company_id.as_str())
                .bind(self.actor.user_id.as_str())
                .bind(self.actor.user_id.as_str())
                .fetch_all(&mut *self.connection)
                .await?;
            rows.iter().map(change_row).collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_statements_are_company_scoped_selects_on_the_owner_table() {
        for statement in [EXISTS_SQL, CHANGES_SQL] {
            assert!(statement.starts_with("SELECT "), "{statement}");
            assert!(statement.contains("organization_node_changes"));
            assert!(statement.contains("company_id"));
            assert!(!statement.contains("INSERT") && !statement.contains("UPDATE"));
        }
        assert!(CHANGES_SQL.contains("iam_same_person(c.requested_by,$1,c.company_id)"));
        assert!(FRESH_ASSIGNMENT_SQL.contains("iam_role_allows(a.role,a.company_id,'organization.manage')"));
        assert!(FRESH_ASSIGNMENT_SQL.contains("a.scope_kind='holding'"));
    }
}
