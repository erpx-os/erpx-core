//! Postgres execution for the native stock-transit reads.
//!
//! Statements are the byte-identical owner SQL behind the retained TS
//! `inventory_rd_transit_list` / `_scoped` / `_lines` reads (the `.sql`
//! files the plan route already serves) plus the `_detail_lots` and
//! `_events_with_resolution` statements from `native_command_sql`.
//! Only `?` numbering, binding and `to_jsonb` projection happen here.

use crate::adapters::native_transit_reads::application::{
    InventoryTransitRead, TransitDetail, TransitReadFuture,
};
use crate::adapters::native_transit_reads::domain::{
    DETAIL_VALUE_COUNT, LIST_VALUE_COUNT, TransitDetailRequest, TransitListRequest, invalid,
    not_found, unavailable,
};
use erpx_platform_runtime_server::public::http_support::serde_json::Value;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::postgres::PgArguments;
use sqlx::query::QueryScalar;
use sqlx::{AssertSqlSafe, PgConnection, Postgres};

type RowQuery<'q> = QueryScalar<'q, Postgres, String, PgArguments>;

pub const LIST_SQL: &str = include_str!("../native-inventory-transit-list.sql");
pub const SCOPED_SQL: &str = include_str!("../native-inventory-transit-scoped.sql");
pub const LINES_SQL: &str = include_str!("../native-inventory-transit-lines.sql");
/// Verbatim `RD_TRANSIT_DETAIL_LOTS` from `native_command_sql`.
pub const LOTS_SQL: &str = "SELECT tl.*,l.lot_code,l.serial_number,l.expiry_date,COALESCE((SELECT SUM(le.quantity_milli) FROM inventory_transit_lot_events le JOIN inventory_transit_events e ON e.id=le.event_id WHERE le.transit_lot_id=tl.id AND e.kind='loss_requested' AND NOT EXISTS(SELECT 1 FROM inventory_transit_events r WHERE r.proposal_id=e.id)),0) pending_loss_milli FROM inventory_transit_lots tl JOIN inventory_lots l ON l.id=tl.lot_id JOIN inventory_transit_lines line ON line.id=tl.transit_line_id WHERE line.transit_id=? ORDER BY line.id,l.expiry_date NULLS LAST,l.id";
/// Verbatim `SQL_RD_TRANSIT_EVENTS_WITH_RESOLUTION` from `native_command_sql`.
pub const EVENTS_SQL: &str = "SELECT e.*,(SELECT r.kind FROM inventory_transit_events r WHERE r.proposal_id=e.id) resolution FROM inventory_transit_events e WHERE e.transit_id=? ORDER BY e.created_at,e.id";

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn statement(sql: &str, alias: &str) -> String {
    format!(
        "SELECT to_jsonb({alias})::text FROM ({}) {alias}",
        numbered(sql)
    )
}

fn bind_values<'q>(
    mut query: RowQuery<'q>,
    values: Vec<Value>,
) -> Result<RowQuery<'q>, BusinessError> {
    for value in values {
        query = match value {
            Value::Null => query.bind(Option::<&str>::None),
            Value::Bool(flag) => query.bind(flag),
            Value::Number(number) => match number.as_i64() {
                Some(integer) => query.bind(integer),
                None => {
                    return Err(invalid(
                        "INVENTORY_TRANSIT_BIND_INVALID",
                        "Bounded scalars only.",
                    ));
                }
            },
            Value::String(text) => query.bind(text),
            Value::Array(_) | Value::Object(_) => {
                return Err(invalid(
                    "INVENTORY_TRANSIT_BIND_INVALID",
                    "Bounded scalars only.",
                ));
            }
        };
    }
    Ok(query)
}

async fn run(
    connection: &mut PgConnection,
    sql: &str,
    alias: &str,
    values: Vec<Value>,
) -> Result<Vec<Value>, PgTransactionError<BusinessError>> {
    let query = sqlx::query_scalar::<_, String>(AssertSqlSafe(statement(sql, alias)));
    let query = bind_values(query, values).map_err(PgTransactionError::Business)?;
    let texts = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    texts
        .into_iter()
        .map(|text| {
            serde_json::from_str(&text).map_err(|_| PgTransactionError::Business(unavailable()))
        })
        .collect::<Result<Vec<Value>, PgTransactionError<BusinessError>>>()
}

pub struct PgInventoryTransitRead {
    pool: DatabasePool,
}

impl PgInventoryTransitRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl InventoryTransitRead for PgInventoryTransitRead {
    fn list<'a>(&'a self, request: &'a TransitListRequest) -> TransitReadFuture<'a, Vec<Value>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let request = request.clone();
        Box::pin(async move {
            let result = unit
                .run_once(TransactionOptions::default(), move |connection| {
                    let request = request.clone();
                    Box::pin(async move {
                        request.validate().map_err(PgTransactionError::Business)?;
                        let values = request.values();
                        if values.len() != LIST_VALUE_COUNT {
                            return Err(PgTransactionError::Business(invalid(
                                "INVENTORY_TRANSIT_BIND_INVALID",
                                "Bounded scalars only.",
                            )));
                        }
                        run(connection, LIST_SQL, "__transit_list", values).await
                    })
                })
                .await;
            match result {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }

    fn detail<'a>(
        &'a self,
        request: &'a TransitDetailRequest,
    ) -> TransitReadFuture<'a, TransitDetail> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let request = request.clone();
        Box::pin(async move {
            let result = unit
                .run_once(TransactionOptions::default(), move |connection| {
                    let request = request.clone();
                    Box::pin(async move {
                        request.validate().map_err(PgTransactionError::Business)?;
                        let values = request.values();
                        if values.len() != DETAIL_VALUE_COUNT {
                            return Err(PgTransactionError::Business(invalid(
                                "INVENTORY_TRANSIT_BIND_INVALID",
                                "Bounded scalars only.",
                            )));
                        }
                        let mut scoped = run(connection, SCOPED_SQL, "__transit", values).await?;
                        if scoped.is_empty() {
                            return Err(PgTransactionError::Business(not_found()));
                        }
                        let transit = scoped.remove(0);
                        let lines = run(
                            connection,
                            LINES_SQL,
                            "__transit_lines",
                            request.child_values(),
                        )
                        .await?;
                        let lots = run(
                            connection,
                            LOTS_SQL,
                            "__transit_lots",
                            request.child_values(),
                        )
                        .await?;
                        let events = run(
                            connection,
                            EVENTS_SQL,
                            "__transit_events",
                            request.child_values(),
                        )
                        .await?;
                        Ok(TransitDetail {
                            transit,
                            lines,
                            lots,
                            events,
                        })
                    })
                })
                .await;
            match result {
                Ok(detail) => Ok(detail),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json::json;

    #[test]
    fn statements_number_retained_placeholders() {
        let list = statement(LIST_SQL, "__transit_list");
        assert!(list.contains("d.company_id=$1"));
        assert!(
            list.contains("($2::text IS NULL OR d.source_branch_id=$3 OR d.target_branch_id=$4)")
        );
        assert!(list.contains("ORDER BY d.due_date,d.id"));
        assert!(!list.contains('?'));
        let scoped = statement(SCOPED_SQL, "__transit");
        assert!(scoped.contains("d.id=$1 AND d.company_id=$2"));
        assert!(
            scoped.contains("($3::text IS NULL OR d.source_branch_id=$4 OR d.target_branch_id=$5)")
        );
        assert!(!statement(LINES_SQL, "__l").contains('?'));
        assert!(statement(LOTS_SQL, "__l").contains("pending_loss_milli"));
        assert!(
            statement(EVENTS_SQL, "__e")
                .contains("resolution FROM inventory_transit_events e WHERE e.transit_id=$1")
        );
    }

    #[test]
    fn owner_sql_preserves_ts_projection_fragments() {
        for fragment in [
            "dispatch_candidates",
            "receivable_count",
            "pending_loss_authors",
            "JOIN commerce_warehouses s ON s.id=d.source_warehouse_id",
            "JOIN commerce_warehouses w ON w.id=d.target_warehouse_id",
        ] {
            assert!(LIST_SQL.contains(fragment), "missing {fragment}");
            assert!(SCOPED_SQL.contains(fragment), "missing {fragment}");
        }
        assert!(LINES_SQL.contains("pending_loss_milli"));
    }

    #[test]
    fn sql_files_match_plan_route_sources() {
        // Pin: postgres consts are the same .sql files the command-plan
        // route serves (`native-inventory-transit-*.sql`), not copies.
        assert_eq!(
            LIST_SQL,
            include_str!("../native-inventory-transit-list.sql")
        );
        assert_eq!(
            SCOPED_SQL,
            include_str!("../native-inventory-transit-scoped.sql")
        );
        assert_eq!(
            LINES_SQL,
            include_str!("../native-inventory-transit-lines.sql")
        );
    }

    #[test]
    fn bind_rejects_non_scalars() {
        let query = sqlx::query_scalar::<_, String>(AssertSqlSafe(
            "SELECT to_jsonb(r)::text FROM (SELECT 1 AS n) r",
        ));
        assert!(bind_values(query, vec![json!("c1"), json!(null)]).is_ok());
        let query = sqlx::query_scalar::<_, String>(AssertSqlSafe(
            "SELECT to_jsonb(r)::text FROM (SELECT 1 AS n) r",
        ));
        assert!(bind_values(query, vec![json!({"x": 1})]).is_err());
    }
}
