//! Owner-local landed-cost detail read: gates first, then the scoped header
//! and child reads, on the caller's connection.
//!
//! Rust port of the retained TypeScript chain behind
//! `GET /api/v1/holdings/{slug}/landed-costs/{id}`:
//! `landedCostDetail` → `getLandedCost` (`readable` +
//! `requireLandedCostPurchasedRead` + `scopedCost`) → the three
//! `inventory_rd_landed_cost_detail_*` child reads. Gate order, error
//! codes/messages and bind order match the retained adapter exactly:
//!
//! 1. `readable`: `finance.read` permission, then no department scope;
//! 2. purchase admission (skipped only when enforcement is disabled):
//!    current-assignment revalidation, the original receipt witness, then
//!    the `history` axis over the three retained capabilities;
//! 3. the Company/branch-scoped header row, then lines/lots/events by id.
//!
//! Binding contract (same shape as `landed_cost_work`): composition
//! verifies the account proof and Holding scope, projects the authorized
//! work context onto [`LandedCostDetailActor`], resolves the enforcement
//! mode and binds the Commercial reader behind
//! [`InventoryPurchaseAccessPort`], then calls
//! [`read_landed_cost_detail_pg`] on its own connection. This module never
//! opens a transaction and never accepts a predicate from the caller.

use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryPurchaseAccessPort, InventoryPurchasedAccess, statement_sql,
};
use crate::adapters::native_command_sql::{
    INVENTORY_RD_LANDED_COST_SCOPE_ALLOWED, INVENTORY_RD_LANDED_SOURCE,
    RD_LANDED_COST_DETAIL_EVENTS, RD_LANDED_COST_DETAIL_LINES, RD_LANDED_COST_DETAIL_LOTS,
};
use crate::adapters::native_landed_cost_detail::domain::{
    LANDED_COST_CAPABILITIES, access_changed_closed, access_changed_stale, finance_scope_required,
    invalid_request, not_found, package_required, permission_required, receipt_unavailable,
    unavailable, valid_id,
};
use crate::adapters::native_lane_17::domain::LaneReadKind;
use crate::adapters::native_lane_17::postgres::statement as lane17_statement;
use erpx_platform_runtime_server::public::http_support::serde_json::{self, Value};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::{AssertSqlSafe, PgConnection};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;
type TxResult<T> = Result<T, Error>;

/// The actor facts the retained detail chain reads, projected by the
/// binding from its authorized work context. `has_finance_read` is the
/// retained `hasPermission(actor, "finance.read")` result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LandedCostDetailActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub has_finance_read: bool,
}

/// The complete retained detail payload: scoped header row plus the three
/// child collections, each row in its retained column shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LandedCostDetail {
    pub cost: Value,
    pub lines: Vec<Value>,
    pub lots: Vec<Value>,
    pub events: Vec<Value>,
}

impl LandedCostDetail {
    /// The retained `{cost, lines, lots, events}` object.
    pub fn into_value(self) -> Value {
        serde_json::json!({
            "cost": self.cost,
            "lines": self.lines,
            "lots": self.lots,
            "events": self.events,
        })
    }
}

/// Retained `readable(actor)` gate, in retained order.
fn readable(actor: &LandedCostDetailActor) -> Result<(), BusinessError> {
    if !actor.has_finance_read {
        return Err(permission_required());
    }
    if actor.department_id.is_some() {
        return Err(finance_scope_required());
    }
    Ok(())
}

/// Retained `current(...)` actor-shape pre-check (before its SQL probe).
fn current_precheck(actor: &LandedCostDetailActor) -> Result<(), BusinessError> {
    if actor.department_id.is_some() || !actor.has_finance_read {
        return Err(access_changed_closed());
    }
    Ok(())
}

/// Retained purchase conjunction: `history` over every retained capability.
/// A capability absent from the bound reader's result denies (fail closed,
/// matching the attachment-purchase port's denied default).
fn history_granted(accesses: &BTreeMap<String, InventoryPurchasedAccess>) -> bool {
    LANDED_COST_CAPABILITIES
        .iter()
        .all(|capability| accesses.get(*capability).is_some_and(|axis| axis.history))
}

async fn child_rows(connection: &mut PgConnection, kind: &str, id: &str) -> TxResult<Vec<Value>> {
    let sql = format!(
        "SELECT COALESCE(jsonb_agg(to_jsonb(__landed_cost_detail_child)),'[]'::jsonb)::text \
         FROM ({}) __landed_cost_detail_child",
        statement_sql(kind)
    );
    let text: String = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
        .bind(id)
        .fetch_one(&mut *connection)
        .await?;
    serde_json::from_str(&text).map_err(|_| PgTransactionError::Business(unavailable()))
}

/// Read one landed-cost detail in retained gate/SQL order on the caller's
/// connection. `mode` is the composition-resolved commerce enforcement
/// mode; `Disabled` skips purchase admission exactly like the retained
/// `undefined` access fact.
pub async fn read_landed_cost_detail_pg(
    connection: &mut PgConnection,
    actor: &LandedCostDetailActor,
    id: &str,
    mode: InventoryEnforcementMode,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
) -> TxResult<LandedCostDetail> {
    if !valid_id(id)
        || !valid_id(&actor.company_id)
        || actor
            .branch_id
            .as_deref()
            .is_some_and(|branch| !valid_id(branch))
    {
        return Err(invalid_request("INVENTORY_LANDED_COST_DETAIL_REQUEST_INVALID").into());
    }
    readable(actor)?;
    if mode != InventoryEnforcementMode::Disabled {
        current_precheck(actor)?;
        let allowed: bool = sqlx::query_scalar(AssertSqlSafe(
            statement_sql(INVENTORY_RD_LANDED_COST_SCOPE_ALLOWED).as_str(),
        ))
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .bind(&actor.role)
        .bind("finance.read")
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .fetch_one(&mut *connection)
        .await?;
        if !allowed {
            return Err(access_changed_stale().into());
        }
        let witness: Option<String> = sqlx::query_scalar(AssertSqlSafe(
            statement_sql(INVENTORY_RD_LANDED_SOURCE).as_str(),
        ))
        .bind(id)
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await?;
        if witness.is_none() {
            return Err(receipt_unavailable().into());
        }
        let accesses = facts
            .purchased_accesses(
                connection,
                &actor.company_id,
                &LANDED_COST_CAPABILITIES,
                mode,
                now,
            )
            .await?;
        if !history_granted(&accesses) {
            return Err(package_required().into());
        }
    }
    let cost_text: Option<String> = sqlx::query_scalar(AssertSqlSafe(
        lane17_statement(LaneReadKind::LandedCostScoped).as_str(),
    ))
    .bind(id)
    .bind(&actor.company_id)
    .bind(actor.branch_id.as_deref())
    .bind(actor.branch_id.as_deref())
    .fetch_optional(&mut *connection)
    .await?;
    let Some(cost_text) = cost_text else {
        return Err(not_found().into());
    };
    let cost: Value = serde_json::from_str(&cost_text)
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    let lines = child_rows(connection, RD_LANDED_COST_DETAIL_LINES, id).await?;
    let lots = child_rows(connection, RD_LANDED_COST_DETAIL_LOTS, id).await?;
    let events = child_rows(connection, RD_LANDED_COST_DETAIL_EVENTS, id).await?;
    Ok(LandedCostDetail {
        cost,
        lines,
        lots,
        events,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> LandedCostDetailActor {
        LandedCostDetailActor {
            user_id: "finance-a".into(),
            assignment_id: "assignment-a".into(),
            role: "finance".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            has_finance_read: true,
        }
    }

    #[test]
    fn readable_checks_permission_before_department_scope() {
        let mut denied = actor();
        denied.has_finance_read = false;
        denied.department_id = Some("department-1".into());
        let error = readable(&denied).expect_err("denied");
        assert_eq!(error.code, "PERMISSION_REQUIRED");

        let mut department = actor();
        department.department_id = Some("department-1".into());
        let error = readable(&department).expect_err("denied");
        assert_eq!(error.code, "FINANCE_SCOPE_REQUIRED");

        assert!(readable(&actor()).is_ok());
    }

    #[test]
    fn current_precheck_denies_department_and_missing_permission() {
        let mut department = actor();
        department.department_id = Some("department-1".into());
        let error = current_precheck(&department).expect_err("denied");
        assert_eq!(error.code, "LANDED_COST_ACCESS_CHANGED");
        assert_eq!(
            error.message,
            "Choose a current original Finance assignment for landed cost."
        );

        let mut denied = actor();
        denied.has_finance_read = false;
        assert_eq!(
            current_precheck(&denied).expect_err("denied").code,
            "LANDED_COST_ACCESS_CHANGED"
        );
        assert!(current_precheck(&actor()).is_ok());
    }

    #[test]
    fn history_requires_every_retained_capability() {
        let granted = InventoryPurchasedAccess {
            new_work: true,
            settle_existing: true,
            history: true,
        };
        let mut all: BTreeMap<String, InventoryPurchasedAccess> = LANDED_COST_CAPABILITIES
            .iter()
            .map(|capability| (capability.to_string(), granted))
            .collect();
        assert!(history_granted(&all));

        all.insert(
            "supply.receiving".into(),
            InventoryPurchasedAccess {
                history: false,
                ..granted
            },
        );
        assert!(!history_granted(&all));

        all.remove("supply.stock");
        assert!(!history_granted(&all));
    }

    #[test]
    fn detail_value_keeps_the_retained_object_shape() {
        let value = LandedCostDetail {
            cost: serde_json::json!({"id": "cost-1"}),
            lines: vec![serde_json::json!({"id": "line-1"})],
            lots: Vec::new(),
            events: vec![serde_json::json!({"id": "event-1"})],
        }
        .into_value();
        assert_eq!(
            value,
            serde_json::json!({
                "cost": {"id": "cost-1"},
                "lines": [{"id": "line-1"}],
                "lots": [],
                "events": [{"id": "event-1"}],
            })
        );
    }
}
