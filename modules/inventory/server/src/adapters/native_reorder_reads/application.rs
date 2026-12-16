//! Owner-local reorder-policy list read: gates first, then the retained
//! lane-17 statement, on the caller's connection.
//!
//! Rust port of the retained TypeScript chain behind
//! `GET /api/v1/holdings/{slug}/commerce/reorder-policies`:
//! `listInventoryReorderPolicies` (permission, then Company/Branch
//! scope) → the lane-17 `reorder_policies` owner statement. There is
//! no purchase gate in the retained chain. Gate order, error
//! codes/messages and bind order match the retained adapter exactly.
//!
//! Binding contract (same shape as `native_landed_cost_detail`):
//! composition verifies the account proof and Holding scope, projects
//! the authorized work context onto [`ReorderReadActor`], then calls
//! [`read_reorder_policies_pg`] on its own connection. This module
//! never opens a transaction and never accepts a predicate.

use crate::adapters::native_lane_17::domain::LaneReadKind;
use crate::adapters::native_lane_17::postgres::numbered_owner_sql;
use crate::adapters::native_reorder_reads::domain::{
    forbidden, invalid_request, scope_required, unavailable, valid_id,
};
use erpx_platform_runtime_server::public::http_support::serde_json::{self, Value};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{AssertSqlSafe, PgConnection};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// The actor facts the retained list chain reads, projected by the
/// binding from its authorized work context. `has_inventory_read` is
/// the retained `hasPermission(actor, "inventory.read")` result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReorderReadActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub has_inventory_read: bool,
}

/// Retained gate order: permission first, then department scope.
fn readable(actor: &ReorderReadActor) -> Result<(), BusinessError> {
    if !actor.has_inventory_read {
        return Err(forbidden());
    }
    if actor.department_id.is_some() {
        return Err(scope_required());
    }
    Ok(())
}

fn actor_ids_valid(actor: &ReorderReadActor) -> bool {
    valid_id(&actor.company_id) && actor.branch_id.as_deref().map(valid_id).unwrap_or(true)
}

/// Read the reorder-policy list in retained order on the caller's
/// connection. Binds are `[company_id, branch_id, branch_id]`, exactly
/// as the retained adapter bound the lane-17 statement.
pub async fn read_reorder_policies_pg(
    connection: &mut PgConnection,
    actor: &ReorderReadActor,
) -> TxResult<Vec<Value>> {
    if !actor_ids_valid(actor) {
        return Err(invalid_request("INVENTORY_REORDER_READ_REQUEST_INVALID").into());
    }
    readable(actor)?;
    let inner_sql = numbered_owner_sql(LaneReadKind::ReorderPolicies);
    let sql = format!(
        "SELECT COALESCE(jsonb_agg(to_jsonb(__reorder_row)),'[]'::jsonb)::text \
         FROM ({inner_sql}) __reorder_row"
    );
    let branch = actor.branch_id.clone();
    let text: String = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
        .bind(actor.company_id.clone())
        .bind(branch.clone())
        .bind(branch)
        .fetch_one(&mut *connection)
        .await?;
    serde_json::from_str(&text).map_err(|_| PgTransactionError::Business(unavailable()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> ReorderReadActor {
        ReorderReadActor {
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            has_inventory_read: true,
        }
    }

    #[test]
    fn readable_checks_permission_before_department_scope() {
        let mut denied = actor();
        denied.has_inventory_read = false;
        denied.department_id = Some("department-1".into());
        let error = readable(&denied).expect_err("denied");
        assert_eq!(error.code, "INVENTORY_FORBIDDEN");
        assert_eq!(
            error.message,
            "The current role cannot read inventory reorder policies."
        );

        let mut department = actor();
        department.department_id = Some("department-1".into());
        let error = readable(&department).expect_err("denied");
        assert_eq!(error.code, "INVENTORY_SCOPE_REQUIRED");
        assert_eq!(
            error.message,
            "Use a Company or Branch inventory assignment."
        );

        assert!(readable(&actor()).is_ok());
    }

    #[test]
    fn actor_ids_must_be_bounded() {
        assert!(actor_ids_valid(&actor()));
        let mut bad_company = actor();
        bad_company.company_id = "bad company".into();
        assert!(!actor_ids_valid(&bad_company));
        let mut bad_branch = actor();
        bad_branch.branch_id = Some("a'b".into());
        assert!(!actor_ids_valid(&bad_branch));
    }
}
