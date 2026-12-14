//! Owner-local landed-cost options / for-order reads: gates first,
//! then the retained statements, on the caller's connection.
//!
//! Rust ports of the retained TypeScript chains in
//! `adapters/inventory-landed-costs.ts`:
//!
//! - `landedCostsForOrder`: `readable` (`finance.read`, no department)
//!   → no-id `requireLandedCostPurchasedRead` (`current`
//!   revalidation, then the `history` axis over the three retained
//!   capabilities) → the lane-17 `landed_costs_for_order` statement;
//! - `landedCostOptions`: `finance.write` permission → `readable` →
//!   the same no-id purchase gate → the Finance posted-receipt read
//!   (`POSTED_PURCHASE_RECEIPT_REQUIRED` on miss) → credit accounts
//!   for the receipt chart + the lane-17 moved-stock probe behind a
//!   retained blocker message.
//!
//! Gate order, error codes/messages and bind order match the
//! retained adapters exactly. Binds are `[id, company, branch,
//! branch]` for the scoped statements and `[fulfillment, warehouse,
//! created_at]` plus the lane-17 owner Company witness for the
//! moved-stock probe.
//!
//! Binding contract (same shape as `native_landed_cost_detail`):
//! composition verifies the account proof and Holding scope, projects
//! the authorized work context onto [`LandedOptionsActor`], resolves
//! the enforcement mode, binds the Finance receipt/accounts reader
//! behind [`LandedOptionsFinancePort`], then calls these functions on
//! its own connection. This module never opens a transaction, never
//! accepts a predicate and fails closed while the finance port is
//! unbound.

use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryPurchaseAccessPort, InventoryPurchasedAccess, statement_sql,
};
use crate::adapters::native_command_sql::INVENTORY_RD_LANDED_COST_SCOPE_ALLOWED;
use crate::adapters::native_landed_options::domain::{
    BLOCKER_MESSAGE, LANDED_COST_CAPABILITIES, access_changed_closed, access_changed_stale,
    finance_scope_required, invalid_request, package_required, permission_required,
    posted_receipt_required, unavailable, valid_id,
};
use crate::adapters::native_lane_17::domain::LaneReadKind;
use crate::adapters::native_lane_17::postgres::{
    numbered_owner_sql, statement as lane17_statement,
};
use erpx_platform_runtime_server::public::http_support::serde_json::{self, Value};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::{AssertSqlSafe, PgConnection};
use std::collections::BTreeMap;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// The actor facts the retained chains read, projected by the binding
/// from its authorized work context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LandedOptionsActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub has_finance_write: bool,
    pub has_finance_read: bool,
}

/// The complete retained options payload.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LandedCostOptionsData {
    pub fulfillment: Value,
    pub accounts: Vec<Value>,
    pub blocker: Option<String>,
}

impl LandedCostOptionsData {
    /// The retained `{fulfillment, accounts, blocker}` object.
    pub fn into_value(self) -> Value {
        serde_json::json!({
            "fulfillment": self.fulfillment,
            "accounts": self.accounts,
            "blocker": self.blocker,
        })
    }
}

/// Finance receipt/accounts reader bound by composition: the posted
/// receipt `[fulfillment_id, company_id, branch_id, branch_id]`
/// (`finance_rd_landed_cost_posted_receipt`) and the credit accounts
/// `[company_id, chart_id]`
/// (`finance_rd_landed_cost_credit_accounts`).
pub trait LandedOptionsFinancePort: Send + Sync {
    fn posted_receipt<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        fulfillment_id: &'a str,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> PgWorkFuture<'a, Option<Value>, BusinessError>;

    fn credit_accounts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        chart_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError>;
}

/// Fail-closed finance port used when composition has not bound the
/// Finance readers.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableLandedOptionsFinancePort;

impl LandedOptionsFinancePort for UnavailableLandedOptionsFinancePort {
    fn posted_receipt<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _fulfillment_id: &'a str,
        _company: &'a str,
        _branch: Option<&'a str>,
    ) -> PgWorkFuture<'a, Option<Value>, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }

    fn credit_accounts<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        _chart_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
}

/// Retained `readable(actor)` gate, in retained order.
fn readable(actor: &LandedOptionsActor) -> Result<(), BusinessError> {
    if !actor.has_finance_read {
        return Err(permission_required());
    }
    if actor.department_id.is_some() {
        return Err(finance_scope_required());
    }
    Ok(())
}

/// Retained `landedCostOptions` head: `finance.write` before `readable`.
fn readable_for_options(actor: &LandedOptionsActor) -> Result<(), BusinessError> {
    if !actor.has_finance_write {
        return Err(permission_required());
    }
    readable(actor)
}

fn actor_ids_valid(actor: &LandedOptionsActor) -> bool {
    valid_id(&actor.company_id) && actor.branch_id.as_deref().map(valid_id).unwrap_or(true)
}

/// Retained purchase conjunction: `history` over every retained capability.
fn history_granted(accesses: &BTreeMap<String, InventoryPurchasedAccess>) -> bool {
    LANDED_COST_CAPABILITIES
        .iter()
        .all(|capability| accesses.get(*capability).is_some_and(|axis| axis.history))
}

/// Retained no-id `requireLandedCostPurchasedRead` read half (the
/// source witness runs only for a detail id and never here).
async fn require_purchased_read(
    connection: &mut PgConnection,
    actor: &LandedOptionsActor,
    mode: InventoryEnforcementMode,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
) -> TxResult<()> {
    if mode == InventoryEnforcementMode::Disabled {
        return Ok(());
    }
    if actor.department_id.is_some() || !actor.has_finance_read {
        return Err(access_changed_closed().into());
    }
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
    Ok(())
}

/// One scalar field of a posted-receipt row as a bindable string
/// (the retained chain binds `fulfillment.chart_id` /
/// `fulfillment.warehouse_id` / `fulfillment.created_at` verbatim).
fn text_of(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    }
}

async fn for_order_rows(
    connection: &mut PgConnection,
    actor: &LandedOptionsActor,
    order_id: &str,
) -> TxResult<Vec<Value>> {
    let sql = format!(
        "SELECT COALESCE(jsonb_agg(to_jsonb(__landed_for_order)),'[]'::jsonb)::text \
         FROM ({}) __landed_for_order",
        numbered_owner_sql(LaneReadKind::LandedCostsForOrder)
    );
    let text: String = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
        .bind(order_id)
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_one(&mut *connection)
        .await?;
    serde_json::from_str(&text).map_err(|_| PgTransactionError::Business(unavailable()))
}

/// Read the costs on one purchase order in retained order on the
/// caller's connection.
pub async fn read_landed_costs_for_order_pg(
    connection: &mut PgConnection,
    actor: &LandedOptionsActor,
    order_id: &str,
    mode: InventoryEnforcementMode,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
) -> TxResult<Vec<Value>> {
    if !valid_id(order_id) || !actor_ids_valid(actor) {
        return Err(invalid_request("INVENTORY_LANDED_OPTIONS_REQUEST_INVALID").into());
    }
    readable(actor)?;
    require_purchased_read(connection, actor, mode, now, facts).await?;
    for_order_rows(connection, actor, order_id).await
}

/// Read the landed-cost options for one fulfillment in retained
/// order on the caller's connection.
pub async fn read_landed_cost_options_pg(
    connection: &mut PgConnection,
    actor: &LandedOptionsActor,
    fulfillment_id: &str,
    mode: InventoryEnforcementMode,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
    finance_port: &dyn LandedOptionsFinancePort,
) -> TxResult<LandedCostOptionsData> {
    if !valid_id(fulfillment_id) || !actor_ids_valid(actor) {
        return Err(invalid_request("INVENTORY_LANDED_OPTIONS_REQUEST_INVALID").into());
    }
    readable_for_options(actor)?;
    require_purchased_read(connection, actor, mode, now, facts).await?;
    let fulfillment = finance_port
        .posted_receipt(
            connection,
            fulfillment_id,
            &actor.company_id,
            actor.branch_id.as_deref(),
        )
        .await?
        .ok_or_else(|| PgTransactionError::Business(posted_receipt_required()))?;
    let chart_id = text_of(&fulfillment, "chart_id");
    let accounts = finance_port
        .credit_accounts(connection, &actor.company_id, chart_id.as_deref())
        .await?;
    let warehouse_id = text_of(&fulfillment, "warehouse_id");
    let sql = lane17_statement(LaneReadKind::LandedCostMovedStock);
    let mut query = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql.as_str()));
    query = query.bind(fulfillment_id);
    query = match &warehouse_id {
        Some(text) => query.bind(text.clone()),
        None => query.bind(Option::<String>::None),
    };
    // The ledger `created_at` is BIGINT: a numeric receipt instant
    // must bind as i64, not as text (bigint > text does not exist).
    query = match fulfillment.get("created_at") {
        Some(Value::Number(number)) => match number.as_i64() {
            Some(value) => query.bind(value),
            None => query.bind(Option::<i64>::None),
        },
        Some(Value::String(text)) => query.bind(text.clone()),
        _ => query.bind(Option::<String>::None),
    };
    query = query.bind(&actor.company_id);
    let texts = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    let moved = texts.len();
    Ok(LandedCostOptionsData {
        fulfillment,
        accounts,
        blocker: (moved > 0).then(|| BLOCKER_MESSAGE.to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> LandedOptionsActor {
        LandedOptionsActor {
            user_id: "finance-a".into(),
            assignment_id: "assignment-a".into(),
            role: "finance".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            has_finance_write: true,
            has_finance_read: true,
        }
    }

    #[test]
    fn readable_checks_finance_read_before_department_scope() {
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
    fn options_readable_checks_finance_write_first() {
        let mut denied = actor();
        denied.has_finance_write = false;
        denied.has_finance_read = false;
        let error = readable_for_options(&denied).expect_err("denied");
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert!(readable_for_options(&actor()).is_ok());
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
            "supply.stock".into(),
            InventoryPurchasedAccess {
                history: false,
                ..granted
            },
        );
        assert!(!history_granted(&all));

        all.remove("supply.receiving");
        assert!(!history_granted(&all));
    }

    #[test]
    fn options_value_keeps_the_retained_object_shape() {
        let value = LandedCostOptionsData {
            fulfillment: serde_json::json!({"id": "fulfillment-1"}),
            accounts: vec![serde_json::json!({"id": "account-1"})],
            blocker: None,
        }
        .into_value();
        assert_eq!(
            value,
            serde_json::json!({
                "fulfillment": {"id": "fulfillment-1"},
                "accounts": [{"id": "account-1"}],
                "blocker": null,
            })
        );
        let blocked = LandedCostOptionsData {
            blocker: Some(BLOCKER_MESSAGE.to_owned()),
            ..LandedCostOptionsData {
                fulfillment: serde_json::json!({"id": "fulfillment-1"}),
                accounts: Vec::new(),
                blocker: None,
            }
        }
        .into_value();
        assert_eq!(blocked["blocker"], serde_json::json!(BLOCKER_MESSAGE));
    }

    #[test]
    fn receipt_fields_bind_as_text() {
        let row = serde_json::json!({"chart_id": "chart-1", "warehouse_id": 7, "created_at": "2026-01-01"});
        assert_eq!(text_of(&row, "chart_id").as_deref(), Some("chart-1"));
        assert_eq!(text_of(&row, "warehouse_id").as_deref(), Some("7"));
        assert_eq!(text_of(&row, "missing"), None);
        let non_scalar = serde_json::json!({"flag": true, "nothing": null, "nested": {"id": 1}});
        assert_eq!(text_of(&non_scalar, "flag"), None);
        assert_eq!(text_of(&non_scalar, "nothing"), None);
        assert_eq!(text_of(&non_scalar, "nested"), None);
    }
}
