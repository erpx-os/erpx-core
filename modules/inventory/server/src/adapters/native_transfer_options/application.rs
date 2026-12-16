//! Owner-local transfer-options read: gates first, then the retained
//! statements, on the caller's connection.
//!
//! Rust port of the retained TypeScript chain behind
//! `transferOptions` (`adapters/inventory-transfers.ts`):
//! `inventory.prepare` permission → `readable` (`canReadCounts`) →
//! no-target `requireTransferPurchasedRead` (`current` revalidation
//! for `inventory.read`, then the `supply.transfers` history axis) →
//! Commerce active warehouses / available stock behind
//! [`TransferOptionsReadPort`] plus the Inventory-owned option-lots
//! statement. The `sources` subset is the retained in-memory filter
//! (`!branchId || branchId === warehouse.branch_id`). Gate order,
//! error codes/messages and bind order match the retained adapter.
//!
//! Binding contract (same shape as `native_landed_cost_detail`):
//! composition verifies the account proof and Holding scope, projects
//! the authorized work context onto [`TransferOptionsActor`],
//! resolves the enforcement mode and binds the Commerce options
//! reader, then calls [`read_transfer_options_pg`] on its own
//! connection. This module never opens a transaction, never accepts
//! a predicate and fails closed while the options port is unbound.

use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryPurchaseAccessPort, statement_sql,
};
use crate::adapters::native_command_sql::{
    INVENTORY_RD_TRANSFER_SCOPE_ALLOWED, RD_TRANSFER_OPTION_LOTS,
};
use crate::adapters::native_transfer_options::domain::{
    TRANSFER_CAPABILITIES, access_changed_department, access_changed_permission,
    access_changed_stale, invalid_request, package_required, permission_required, scope_required,
    unavailable, valid_id,
};
use erpx_platform_runtime_server::public::http_support::serde_json::{self, Value};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::{AssertSqlSafe, PgConnection};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// The actor facts the retained options chain reads, projected by the
/// binding from its authorized work context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferOptionsActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub has_inventory_prepare: bool,
    pub has_inventory_read: bool,
}

/// Commerce-owned options rows (active warehouses + available stock).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TransferOptionsCommerceData {
    pub warehouses: Vec<Value>,
    pub stock: Vec<Value>,
}

/// The complete retained options payload.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TransferOptionsData {
    pub warehouses: Vec<Value>,
    pub sources: Vec<Value>,
    pub stock: Vec<Value>,
    pub lots: Vec<Value>,
}

impl TransferOptionsData {
    /// The retained `{warehouses, sources, stock, lots}` object.
    pub fn into_value(self) -> Value {
        serde_json::json!({
            "warehouses": self.warehouses,
            "sources": self.sources,
            "stock": self.stock,
            "lots": self.lots,
        })
    }
}

/// Commerce options reader bound by composition: active warehouses
/// `[company_id]` (`commerce_rd_transfer_active_warehouses`) and
/// available stock `[company_id, branch_id, branch_id]`
/// (`commerce_rd_transfer_stock_available`).
pub trait TransferOptionsReadPort: Send + Sync {
    fn warehouses_stock<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> PgWorkFuture<'a, TransferOptionsCommerceData, BusinessError>;
}

/// Fail-closed options port used when composition has not bound the
/// Commerce readers.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableTransferOptionsReadPort;

impl TransferOptionsReadPort for UnavailableTransferOptionsReadPort {
    fn warehouses_stock<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        _branch: Option<&'a str>,
    ) -> PgWorkFuture<'a, TransferOptionsCommerceData, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
}

/// Retained gate order: `inventory.prepare` first, then `readable`.
fn readable(actor: &TransferOptionsActor) -> Result<(), BusinessError> {
    if !actor.has_inventory_prepare {
        return Err(permission_required());
    }
    if actor.department_id.is_some() || !actor.has_inventory_read {
        return Err(scope_required());
    }
    Ok(())
}

fn actor_ids_valid(actor: &TransferOptionsActor) -> bool {
    valid_id(&actor.company_id) && actor.branch_id.as_deref().map(valid_id).unwrap_or(true)
}

/// Retained subset: `!branchId || branchId === warehouse.branch_id`
/// (a missing or non-string `branch_id` never matches a branch actor).
fn sources_of(warehouses: &[Value], branch_id: Option<&str>) -> Vec<Value> {
    warehouses
        .iter()
        .filter(|warehouse| {
            branch_id.is_none() || warehouse.get("branch_id").and_then(Value::as_str) == branch_id
        })
        .cloned()
        .collect()
}

/// Read the transfer options in retained order on the caller's
/// connection. `mode` is the composition-resolved commerce
/// enforcement mode; `Disabled` skips purchase admission exactly
/// like the retained `undefined` access fact.
pub async fn read_transfer_options_pg(
    connection: &mut PgConnection,
    actor: &TransferOptionsActor,
    mode: InventoryEnforcementMode,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
    options_port: &dyn TransferOptionsReadPort,
) -> TxResult<TransferOptionsData> {
    if !actor_ids_valid(actor) {
        return Err(invalid_request("INVENTORY_TRANSFER_OPTIONS_REQUEST_INVALID").into());
    }
    readable(actor)?;
    if mode != InventoryEnforcementMode::Disabled {
        if actor.department_id.is_some() {
            return Err(access_changed_department().into());
        }
        if !actor.has_inventory_read {
            return Err(access_changed_permission().into());
        }
        let allowed: bool = sqlx::query_scalar(AssertSqlSafe(
            statement_sql(INVENTORY_RD_TRANSFER_SCOPE_ALLOWED).as_str(),
        ))
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .bind(&actor.role)
        .bind("inventory.read")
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
                &TRANSFER_CAPABILITIES,
                mode,
                now,
            )
            .await?;
        let history = accesses
            .get("supply.transfers")
            .is_some_and(|access| access.history);
        if !history {
            return Err(package_required().into());
        }
    }
    let commerce = options_port
        .warehouses_stock(connection, &actor.company_id, actor.branch_id.as_deref())
        .await?;
    let sources = sources_of(&commerce.warehouses, actor.branch_id.as_deref());
    let sql = format!(
        "SELECT COALESCE(jsonb_agg(to_jsonb(__transfer_option_lot)),'[]'::jsonb)::text \
         FROM ({}) __transfer_option_lot",
        statement_sql(RD_TRANSFER_OPTION_LOTS)
    );
    let text: String = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_one(&mut *connection)
        .await?;
    let lots: Vec<Value> =
        serde_json::from_str(&text).map_err(|_| PgTransactionError::Business(unavailable()))?;
    Ok(TransferOptionsData {
        warehouses: commerce.warehouses,
        sources,
        stock: commerce.stock,
        lots,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> TransferOptionsActor {
        TransferOptionsActor {
            user_id: "warehouse-a".into(),
            assignment_id: "assignment-a".into(),
            role: "inventory".into(),
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            has_inventory_prepare: true,
            has_inventory_read: true,
        }
    }

    #[test]
    fn readable_checks_prepare_before_scope() {
        let mut denied = actor();
        denied.has_inventory_prepare = false;
        denied.department_id = Some("department-1".into());
        let error = readable(&denied).expect_err("denied");
        assert_eq!(error.code, "PERMISSION_REQUIRED");

        let mut no_read = actor();
        no_read.has_inventory_read = false;
        let error = readable(&no_read).expect_err("denied");
        assert_eq!(error.code, "INVENTORY_SCOPE_REQUIRED");
        assert_eq!(
            error.message,
            "An inventory or finance assignment is required."
        );

        let mut department = actor();
        department.department_id = Some("department-1".into());
        assert_eq!(
            readable(&department).expect_err("denied").code,
            "INVENTORY_SCOPE_REQUIRED"
        );
        assert!(readable(&actor()).is_ok());
    }

    #[test]
    fn sources_keep_company_wide_or_branch_matched_warehouses() {
        let warehouses = vec![
            serde_json::json!({"id": "w-1", "branch_id": "branch-1"}),
            serde_json::json!({"id": "w-2", "branch_id": "branch-2"}),
            serde_json::json!({"id": "w-3"}),
        ];
        assert_eq!(
            sources_of(&warehouses, Some("branch-1")),
            vec![serde_json::json!({"id": "w-1", "branch_id": "branch-1"})]
        );
        assert_eq!(sources_of(&warehouses, None), warehouses);
    }

    #[test]
    fn options_value_keeps_the_retained_object_shape() {
        let value = TransferOptionsData {
            warehouses: vec![serde_json::json!({"id": "w-1"})],
            sources: vec![serde_json::json!({"id": "w-1"})],
            stock: vec![serde_json::json!({"id": "s-1"})],
            lots: vec![serde_json::json!({"id": "l-1"})],
        }
        .into_value();
        assert_eq!(
            value,
            serde_json::json!({
                "warehouses": [{"id": "w-1"}],
                "sources": [{"id": "w-1"}],
                "stock": [{"id": "s-1"}],
                "lots": [{"id": "l-1"}],
            })
        );
    }

    #[test]
    fn actor_ids_must_be_bounded() {
        assert!(actor_ids_valid(&actor()));
        let mut bad = actor();
        bad.company_id = "bad company".into();
        assert!(!actor_ids_valid(&bad));
    }
}
