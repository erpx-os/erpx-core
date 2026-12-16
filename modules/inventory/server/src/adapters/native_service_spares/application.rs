//! Owner-local service-spares read: retained order, on the caller's
//! connection.
//!
//! Rust port of the retained TypeScript chain behind
//! `availableServiceSpares` (`adapters/inventory-consumption.ts` →
//! `application/consumption.ts` `readAvailableServiceSpares`):
//! Commerce available stock behind [`ServiceSparesStockPort`], then
//! the lane-17 `service_spares` owner statement. The retained chain
//! carries no permission or scope gate (its Maintenance caller gates
//! parts reads), so none is invented here. Bind order and the
//! `{stock, lots}` payload shape match the retained adapter exactly.
//!
//! Binding contract (same shape as `native_reorder_reads`):
//! composition verifies the account proof and Holding scope, projects
//! the authorized work context onto [`ServiceSparesActor`], binds the
//! Commerce stock reader, then calls [`read_service_spares_pg`] on
//! its own connection. This module never opens a transaction and
//! never accepts a predicate.

use crate::adapters::native_lane_17::domain::LaneReadKind;
use crate::adapters::native_lane_17::postgres::numbered_owner_sql;
use crate::adapters::native_service_spares::domain::{invalid_request, unavailable, valid_id};
use erpx_platform_runtime_server::public::http_support::serde_json::{self, Value};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{AssertSqlSafe, PgConnection};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// The actor facts the retained spares chain reads, projected by the
/// binding from its authorized work context. The retained chain
/// reads only the company from the actor; the branch is the explicit
/// selector parameter, exactly like the TypeScript signature.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceSparesActor {
    pub company_id: String,
}

/// The complete retained spares payload.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ServiceSparesData {
    pub stock: Vec<Value>,
    pub lots: Vec<Value>,
}

impl ServiceSparesData {
    /// The retained `{stock, lots}` object.
    pub fn into_value(self) -> Value {
        serde_json::json!({
            "stock": self.stock,
            "lots": self.lots,
        })
    }
}

/// Commerce available-stock reader bound by composition
/// (`commerce_rd_stock_available_rows`, binds `[company_id, branch_id]`).
pub trait ServiceSparesStockPort: Send + Sync {
    fn stock<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        branch: &'a str,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError>;
}

/// Fail-closed stock port used when composition has not bound the
/// Commerce reader.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableServiceSparesStockPort;

impl ServiceSparesStockPort for UnavailableServiceSparesStockPort {
    fn stock<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        _branch: &'a str,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
}

fn actor_ids_valid(actor: &ServiceSparesActor, branch_id: &str) -> bool {
    valid_id(&actor.company_id) && valid_id(branch_id)
}

/// Read the service spares in retained order on the caller's
/// connection: stock first, then the lane-17 lots statement bound
/// `[company_id, branch_id]`, exactly as the retained adapter bound
/// both reads.
pub async fn read_service_spares_pg(
    connection: &mut PgConnection,
    actor: &ServiceSparesActor,
    branch_id: &str,
    stock_port: &dyn ServiceSparesStockPort,
) -> TxResult<ServiceSparesData> {
    if !actor_ids_valid(actor, branch_id) {
        return Err(invalid_request("INVENTORY_SERVICE_SPARES_REQUEST_INVALID").into());
    }
    let stock = stock_port
        .stock(connection, &actor.company_id, branch_id)
        .await?;
    let inner_sql = numbered_owner_sql(LaneReadKind::ServiceSpares);
    let sql = format!(
        "SELECT COALESCE(jsonb_agg(to_jsonb(__spares_row)),'[]'::jsonb)::text \
         FROM ({inner_sql}) __spares_row"
    );
    let text: String = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
        .bind(actor.company_id.clone())
        .bind(branch_id.to_owned())
        .fetch_one(&mut *connection)
        .await?;
    let lots: Vec<Value> =
        serde_json::from_str(&text).map_err(|_| PgTransactionError::Business(unavailable()))?;
    Ok(ServiceSparesData { stock, lots })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> ServiceSparesActor {
        ServiceSparesActor {
            company_id: "company-1".into(),
        }
    }

    #[test]
    fn actor_and_branch_ids_must_be_bounded() {
        assert!(actor_ids_valid(&actor(), "branch-1"));
        let bad_company = ServiceSparesActor {
            company_id: "bad company".into(),
        };
        assert!(!actor_ids_valid(&bad_company, "branch-1"));
        assert!(!actor_ids_valid(&actor(), "a'b"));
        assert!(!actor_ids_valid(&actor(), ""));
    }

    #[test]
    fn spares_value_keeps_retained_shape() {
        let value = ServiceSparesData {
            stock: vec![serde_json::json!({"sku": "SKU-1"})],
            lots: vec![serde_json::json!({"lot_id": "lot-1"})],
        }
        .into_value();
        assert_eq!(
            value,
            serde_json::json!({
                "stock": [{"sku": "SKU-1"}],
                "lots": [{"lot_id": "lot-1"}],
            })
        );
        assert_eq!(
            ServiceSparesData::default().into_value(),
            serde_json::json!({"stock": [], "lots": []})
        );
    }

    #[test]
    fn unavailable_port_satisfies_its_trait() {
        fn stock_port<T: ServiceSparesStockPort>() {}
        stock_port::<UnavailableServiceSparesStockPort>();
        let _port: &dyn ServiceSparesStockPort = &UnavailableServiceSparesStockPort;
    }
}
