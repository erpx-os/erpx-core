//! PostgreSQL adapter for the Manufacturing work-queue read.
//!
//! Executes the registered `open-orders` owner plan
//! ([`RD_OPEN_ORDERS`]/`PLAN_OPEN_ORDERS`, bound through
//! [`bind`](crate::adapters::native_command_sql::bind)) on the
//! caller's already-open serializable Holding transaction — the
//! same statement the retained TypeScript `openOrders` repository
//! read ran through `nativeManufacturingReadAll(MANUFACTURING_RD_OPEN_ORDERS, …)`.
//! No SQL is duplicated here: the plan is resolved from the owner
//! registry and only its `?` markers are converted to Postgres
//! positional binds. The caller owns the transaction; this adapter
//! never commits and never reads another owner's tables (the plan
//! joins only `manufacturing_orders` to its own specifications).

use crate::adapters::native_command_sql::{ReadScope, bind};
use crate::application::manufacturing_work::{ManufacturingWorkFuture, ManufacturingWorkRead};
use crate::domain::bom::BomActor;
use crate::domain::manufacturing_work::{ManufacturingWorkRow, source_invalid};
use crate::public::native_command::RD_OPEN_ORDERS;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const ACTIVE_COMPANY_SQL: &str = "SELECT EXISTS(SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$1 AND kind='company' AND status='active')";

/// Convert the registered plan's `?` markers to Postgres `$n` binds,
/// in placeholder order. No registered statement contains a literal
/// `?` beyond these markers.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut chunks = sql.split('?');
    if let Some(first) = chunks.next() {
        out.push_str(first);
        for (index, chunk) in chunks.enumerate() {
            out.push_str(&format!("${}", index + 1));
            out.push_str(chunk);
        }
    }
    out
}

fn map_row(row: sqlx::postgres::PgRow) -> Result<ManufacturingWorkRow, Error> {
    let mapped = (|| -> Result<ManufacturingWorkRow, sqlx::Error> {
        Ok(ManufacturingWorkRow {
            id: row.try_get("id")?,
            specification_name: row.try_get("specification_name")?,
            planned_quantity_milli: row.try_get("planned_quantity_milli")?,
            status: row.try_get("status")?,
            updated_at: row.try_get("updated_at")?,
        })
    })();
    match mapped {
        Ok(row) => match row.validate_source() {
            Ok(()) => Ok(row),
            Err(error) => Err(error.into()),
        },
        Err(error) => Err(error.into()),
    }
}

pub struct PgManufacturingWork<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgManufacturingWork<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("MANUFACTURING_WORK_TRANSACTION_REQUIRED").into());
        }
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(PersistenceError::new("MANUFACTURING_WORK_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    pub async fn read_rows(
        &mut self,
        actor: &BomActor,
    ) -> Result<Vec<ManufacturingWorkRow>, Error> {
        self.ready().await?;
        let active: bool = sqlx::query_scalar(ACTIVE_COMPANY_SQL)
            .bind(actor.company_id.as_str())
            .fetch_one(&mut *self.connection)
            .await?;
        if !active {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "MANUFACTURING_COMPANY_INACTIVE",
                "The selected Company is not active.",
            )
            .into());
        }
        let branch = actor.branch_id.as_ref().map(|value| value.as_str());
        let bound = bind(
            RD_OPEN_ORDERS,
            &ReadScope {
                company_id: Some(actor.company_id.as_str()),
                branch_id: branch,
                ..ReadScope::default()
            },
        )
        .map_err(|_| Error::from(source_invalid()))?;
        if bound.kind != RD_OPEN_ORDERS || bound.binds.len() != 3 {
            return Err(source_invalid().into());
        }
        let mut query = sqlx::query(AssertSqlSafe(positional(&bound.sql)));
        for value in &bound.binds {
            query = query.bind(value.clone());
        }
        let rows = query.fetch_all(&mut *self.connection).await?;
        rows.into_iter().map(map_row).collect()
    }
}

impl ManufacturingWorkRead for PgManufacturingWork<'_> {
    fn work_rows<'a>(
        &'a mut self,
        actor: &'a BomActor,
    ) -> ManufacturingWorkFuture<'a, Vec<ManufacturingWorkRow>> {
        Box::pin(async move {
            match self.read_rows(actor).await {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::native_command::{BindField, PLAN_OPEN_ORDERS};
    use erpx_platform_shared_server::public::FailureKind;

    #[test]
    fn binder_pins_the_registered_open_orders_plan() {
        assert_eq!(PLAN_OPEN_ORDERS.kind, RD_OPEN_ORDERS);
        assert_eq!(PLAN_OPEN_ORDERS.sql.matches('?').count(), 3);
        assert!(
            PLAN_OPEN_ORDERS
                .sql
                .contains("o.status NOT IN ('completed','cancelled')")
        );
        assert!(PLAN_OPEN_ORDERS.sql.contains("s.name specification_name"));
        assert!(PLAN_OPEN_ORDERS.sql.contains("ORDER BY o.updated_at DESC"));
        for forbidden in [
            "INSERT",
            "UPDATE ",
            "DELETE",
            "RETURNING",
            ";",
            "FOR UPDATE",
        ] {
            assert!(
                !PLAN_OPEN_ORDERS.sql.contains(forbidden),
                "work read must not mutate"
            );
        }

        let scoped = bind(
            RD_OPEN_ORDERS,
            &ReadScope {
                company_id: Some("company"),
                branch_id: Some("branch"),
                ..ReadScope::default()
            },
        )
        .unwrap();
        assert_eq!(scoped.sql, PLAN_OPEN_ORDERS.sql);
        assert_eq!(
            scoped.binds,
            vec![
                Some("company".to_owned()),
                Some("branch".to_owned()),
                Some("branch".to_owned())
            ]
        );

        let unscoped = bind(
            RD_OPEN_ORDERS,
            &ReadScope {
                company_id: Some("company"),
                ..ReadScope::default()
            },
        )
        .unwrap();
        assert_eq!(unscoped.binds, vec![Some("company".to_owned()), None, None]);
    }

    #[test]
    fn positional_conversion_numbers_every_placeholder_in_order() {
        let sql = positional(PLAN_OPEN_ORDERS.sql);
        assert!(!sql.contains('?'));
        for marker in ["$1", "$2", "$3"] {
            assert!(sql.contains(marker), "missing {marker} in {sql}");
        }
        assert!(!sql.contains("$4"));
        assert_eq!(
            positional("SELECT ?::text IS NULL OR x=?"),
            "SELECT $1::text IS NULL OR x=$2"
        );
        assert_eq!(positional("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn plan_identity_scope_and_authority_are_the_retained_workspace_read() {
        // The retained transport planned kind `open-orders` for caller
        // `manufacturing.workspace` (`productionCommandSources.openOrders`).
        assert_eq!(RD_OPEN_ORDERS, "open-orders");
        assert_eq!(PLAN_OPEN_ORDERS.caller, "manufacturing.workspace");
        assert_eq!(
            PLAN_OPEN_ORDERS.binds,
            &[
                BindField::CompanyId,
                BindField::BranchId,
                BindField::BranchId
            ][..]
        );
        assert!(PLAN_OPEN_ORDERS.scope.company);
        assert!(PLAN_OPEN_ORDERS.scope.branch);
        assert!(!PLAN_OPEN_ORDERS.scope.order);
        assert!(!PLAN_OPEN_ORDERS.scope.specification);
        assert!(!PLAN_OPEN_ORDERS.scope.version);
        assert_eq!(PLAN_OPEN_ORDERS.authority.permission, "records.read");
        assert_eq!(PLAN_OPEN_ORDERS.authority.module, "planning|manufacturing");
        assert_eq!(PLAN_OPEN_ORDERS.authority.source, "records.source");
        assert!(PLAN_OPEN_ORDERS.cross_owner.is_empty());

        let scoped = bind(
            RD_OPEN_ORDERS,
            &ReadScope {
                company_id: Some("company"),
                branch_id: Some("branch"),
                ..ReadScope::default()
            },
        )
        .unwrap();
        assert_eq!(scoped.kind, RD_OPEN_ORDERS);
        assert_eq!(scoped.caller, "manufacturing.workspace");
    }

    #[test]
    fn plan_sql_and_positional_output_are_verbatim() {
        // Exact live SQL of the retained `openOrders` repository read; the
        // `?::text` cast binds the nullable branch scope at position 2.
        const LIVE_SQL: &str = "SELECT o.*,s.name specification_name FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id WHERE o.company_id=? AND o.status NOT IN ('completed','cancelled') AND (?::text IS NULL OR o.branch_id=?) ORDER BY o.updated_at DESC";
        assert_eq!(PLAN_OPEN_ORDERS.sql, LIVE_SQL);
        assert!(!LIVE_SQL.contains('$'));

        let sql = positional(LIVE_SQL);
        assert_eq!(
            sql,
            "SELECT o.*,s.name specification_name FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id WHERE o.company_id=$1 AND o.status NOT IN ('completed','cancelled') AND ($2::text IS NULL OR o.branch_id=$3) ORDER BY o.updated_at DESC"
        );
        // Markers appear exactly once each, in bind order.
        let mut seen = Vec::new();
        let bytes = sql.as_bytes();
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == b'$' {
                let mut value = 0usize;
                let mut found = false;
                index += 1;
                while index < bytes.len() && bytes[index].is_ascii_digit() {
                    value = value * 10 + usize::from(bytes[index] - b'0');
                    found = true;
                    index += 1;
                }
                assert!(found, "bare $ in positional output: {sql}");
                seen.push(value);
            } else {
                index += 1;
            }
        }
        assert_eq!(seen, vec![1, 2, 3]);
    }

    #[test]
    fn positional_numbers_two_digit_placeholders_and_edges_in_order() {
        let input = format!(
            "SELECT {}",
            (0..12).map(|_| "?").collect::<Vec<_>>().join(",")
        );
        let expected = format!(
            "SELECT {}",
            (1..=12)
                .map(|n| format!("${n}"))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert_eq!(positional(&input), expected);
        assert_eq!(positional("?"), "$1");
        assert_eq!(positional("x=?"), "x=$1");
        assert_eq!(positional("SELECT ??"), "SELECT $1$2");
        assert_eq!(positional(""), "");
        assert_eq!(
            positional("(?::text IS NULL OR x=?)"),
            "($1::text IS NULL OR x=$2)"
        );
    }

    #[test]
    fn binder_requires_company_and_never_scopes_by_department() {
        // The only required-scope failure this adapter can bind: the actor's
        // Company is mandatory, while a missing branch binds SQL NULL. The
        // adapter passes `Some(company)` always, so this stays unreachable
        // on the live path and collapses to `source_invalid` if ever hit.
        let error = bind(RD_OPEN_ORDERS, &ReadScope::default()).unwrap_err();
        assert_eq!(
            (error.kind, error.code, error.message),
            (
                FailureKind::InvalidInput,
                "MANUFACTURING_READ_SCOPE_REQUIRED",
                "The Manufacturing read needs the current Company.",
            )
        );
        let error = bind(
            "manufacturing-work-unknown",
            &ReadScope {
                company_id: Some("company"),
                ..ReadScope::default()
            },
        )
        .unwrap_err();
        assert_eq!(
            (error.kind, error.code, error.message),
            (
                FailureKind::InvalidInput,
                "MANUFACTURING_READ_PLAN_INVALID",
                "Review the Manufacturing owner read plan.",
            )
        );

        // Department never scopes orders: it changes neither SQL nor binds,
        // with or without a branch scope (retained `openOrders` signature
        // took only Company and branch).
        let with_department = bind(
            RD_OPEN_ORDERS,
            &ReadScope {
                company_id: Some("company"),
                branch_id: Some("branch"),
                department_id: Some("dept"),
                ..ReadScope::default()
            },
        )
        .unwrap();
        assert_eq!(with_department.sql, PLAN_OPEN_ORDERS.sql);
        assert_eq!(
            with_department.binds,
            vec![
                Some("company".to_owned()),
                Some("branch".to_owned()),
                Some("branch".to_owned())
            ]
        );
        let department_only = bind(
            RD_OPEN_ORDERS,
            &ReadScope {
                company_id: Some("company"),
                department_id: Some("dept"),
                ..ReadScope::default()
            },
        )
        .unwrap();
        assert_eq!(
            department_only.binds,
            vec![Some("company".to_owned()), None, None]
        );
    }

    #[test]
    fn active_company_guard_requires_the_actor_company_node_active() {
        assert_eq!(
            ACTIVE_COMPANY_SQL,
            "SELECT EXISTS(SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$1 AND kind='company' AND status='active')"
        );
        assert_eq!(ACTIVE_COMPANY_SQL.matches("$1").count(), 2);
        assert!(!ACTIVE_COMPANY_SQL.contains("$2"));
    }
}
