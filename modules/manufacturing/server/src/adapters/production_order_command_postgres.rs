//! PostgreSQL execution for the native Manufacturing production order
//! command reads.
//!
//! This is the only layer that executes SQL for the command validation reads.
//! The statements reproduce the frozen native read-plan registry
//! (`RD_SCOPED_ORDER`, `RD_ORDER_SPECIFICATION_LINES`,
//! `RD_REPORT_ACTOR_VERSION`, `RD_SPECIFICATION_OPERATION` in
//! `public/native_command.rs`) with `$n` binds, plus the Files-owned
//! `RD_FILES_SET_PURPOSES` statement the retained application reads through
//! the Files owner port. Writes (transition, event, reservation, output
//! report, posting) stay with the owner-write registry and composition; this
//! adapter never opens a transaction and never writes.
use crate::application::production_order_command::{
    AttachmentSetRow, ProductionOrderFuture, ProductionOrderRepository, ReservationRow,
    RoutingOperation, ScopedOrder, SpecificationLine,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use sqlx::{PgConnection, Row as SqlRow};

type Error = PgTransactionError<BusinessError>;

/// `RD_SCOPED_ORDER` with `$n` binds: exact production order reader used
/// before a purchased order command, including the branch-scope predicate.
pub const SCOPED_ORDER_SQL: &str = "SELECT o.id,o.status,o.version,o.specification_id,o.planned_quantity_milli,s.batch_quantity_milli,o.warehouse_id,o.labor_cost_minor,o.overhead_cost_minor,p.tracking_mode output_tracking_mode FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id JOIN commerce_products p ON p.id=s.output_product_id WHERE o.id=$1 AND o.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$3)";

/// `RD_ORDER_SPECIFICATION_LINES` with `$n` binds.
pub const SPECIFICATION_LINES_SQL: &str = "SELECT l.product_id,l.quantity_milli FROM manufacturing_specification_lines l JOIN commerce_products p ON p.id=l.product_id WHERE l.specification_id=$1 ORDER BY l.ordinal";

pub const ORDER_RESERVATIONS_SQL: &str = "SELECT expires_at,consumed_milli,released_milli FROM manufacturing_material_reservations WHERE order_id=$1";

/// `RD_REPORT_ACTOR_VERSION` with `$n` binds.
pub const REPORT_ACTOR_SQL: &str = "SELECT actor_id FROM manufacturing_order_events WHERE order_id=$1 AND action='report' AND version=$2";

/// `RD_SPECIFICATION_OPERATION` with `$n` binds.
pub const OPERATION_SQL: &str = "SELECT id,ordinal FROM manufacturing_specification_operations WHERE id=$1 AND specification_id=$2";

/// Files-owned `RD_FILES_SET_PURPOSES` statement, verbatim. `$2` is the JSON
/// array text of the requested attachment set ids.
pub const ATTACHMENT_SETS_SQL: &str = "SELECT id,purpose_key,component_kind,component_ref FROM attachment_sets WHERE company_id=$1 AND id = ANY(ARRAY(SELECT jsonb_array_elements_text($2::jsonb)))";

pub struct PgProductionOrderRead<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgProductionOrderRead<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    async fn scoped_order(
        &mut self,
        order_id: &str,
        company: &CompanyId,
        branch_id: Option<&str>,
    ) -> Result<Option<ScopedOrder>, Error> {
        let row = sqlx::query(SCOPED_ORDER_SQL)
            .bind(order_id)
            .bind(company.as_str())
            .bind(branch_id)
            .fetch_optional(&mut *self.connection)
            .await?;
        match row {
            Some(row) => Ok(Some(ScopedOrder {
                status: row.try_get("status")?,
                version: row.try_get("version")?,
                specification_id: row.try_get("specification_id")?,
                planned_quantity_milli: row.try_get("planned_quantity_milli")?,
                batch_quantity_milli: row.try_get("batch_quantity_milli")?,
                warehouse_id: row.try_get("warehouse_id")?,
                labor_cost_minor: row.try_get("labor_cost_minor")?,
                overhead_cost_minor: row.try_get("overhead_cost_minor")?,
                output_tracking_mode: row.try_get("output_tracking_mode")?,
            })),
            None => Ok(None),
        }
    }

    async fn spec_lines(
        &mut self,
        specification_id: Option<&str>,
    ) -> Result<Vec<SpecificationLine>, Error> {
        let Some(specification_id) = specification_id else {
            return Ok(Vec::new());
        };
        let rows = sqlx::query(SPECIFICATION_LINES_SQL)
            .bind(specification_id)
            .fetch_all(&mut *self.connection)
            .await?;
        rows.into_iter()
            .map(|row| {
                Ok(SpecificationLine {
                    product_id: row.try_get("product_id")?,
                    quantity_milli: row.try_get("quantity_milli")?,
                })
            })
            .collect()
    }

    async fn reservations(&mut self, order_id: &str) -> Result<Vec<ReservationRow>, Error> {
        let rows = sqlx::query(ORDER_RESERVATIONS_SQL)
            .bind(order_id)
            .fetch_all(&mut *self.connection)
            .await?;
        rows.into_iter()
            .map(|row| {
                Ok(ReservationRow {
                    expires_at: row.try_get("expires_at")?,
                    consumed_milli: row.try_get("consumed_milli")?,
                    released_milli: row.try_get("released_milli")?,
                })
            })
            .collect()
    }

    async fn report_actor(
        &mut self,
        order_id: &str,
        expected_version: i64,
    ) -> Result<Option<String>, Error> {
        let actor = sqlx::query_scalar(REPORT_ACTOR_SQL)
            .bind(order_id)
            .bind(expected_version)
            .fetch_optional(&mut *self.connection)
            .await?;
        Ok(actor)
    }

    async fn operation(
        &mut self,
        operation_id: &str,
        specification_id: Option<&str>,
    ) -> Result<Option<RoutingOperation>, Error> {
        let Some(specification_id) = specification_id else {
            return Ok(None);
        };
        let row = sqlx::query(OPERATION_SQL)
            .bind(operation_id)
            .bind(specification_id)
            .fetch_optional(&mut *self.connection)
            .await?;
        match row {
            Some(row) => Ok(Some(RoutingOperation {
                id: row.try_get("id")?,
                ordinal: row.try_get("ordinal")?,
            })),
            None => Ok(None),
        }
    }

    async fn attachment_sets(
        &mut self,
        company: &CompanyId,
        attachment_set_ids: &[String],
    ) -> Result<Vec<AttachmentSetRow>, Error> {
        let ids_json = serde_json::to_string(attachment_set_ids).map_err(|_| {
            BusinessError::invalid(
                "MANUFACTURING_ORDER_REQUEST_INVALID",
                "Review the production order command details.",
            )
        })?;
        let rows = sqlx::query(ATTACHMENT_SETS_SQL)
            .bind(company.as_str())
            .bind(ids_json)
            .fetch_all(&mut *self.connection)
            .await?;
        rows.into_iter()
            .map(|row| {
                Ok(AttachmentSetRow {
                    purpose_key: row.try_get("purpose_key")?,
                    component_kind: row.try_get("component_kind")?,
                    component_ref: row.try_get("component_ref")?,
                })
            })
            .collect()
    }
}

impl ProductionOrderRepository for PgProductionOrderRead<'_> {
    type Error = Error;

    fn scoped_order<'a>(
        &'a mut self,
        order_id: &'a str,
        company: &'a CompanyId,
        branch_id: Option<&'a str>,
    ) -> ProductionOrderFuture<'a, Option<ScopedOrder>, Error> {
        Box::pin(async move {
            PgProductionOrderRead::scoped_order(self, order_id, company, branch_id).await
        })
    }

    fn order_specification_lines<'a>(
        &'a mut self,
        specification_id: Option<&'a str>,
    ) -> ProductionOrderFuture<'a, Vec<SpecificationLine>, Error> {
        Box::pin(async move { PgProductionOrderRead::spec_lines(self, specification_id).await })
    }

    fn order_reservations<'a>(
        &'a mut self,
        order_id: &'a str,
    ) -> ProductionOrderFuture<'a, Vec<ReservationRow>, Error> {
        Box::pin(async move { PgProductionOrderRead::reservations(self, order_id).await })
    }

    fn current_report_actor<'a>(
        &'a mut self,
        order_id: &'a str,
        expected_version: i64,
    ) -> ProductionOrderFuture<'a, Option<String>, Error> {
        Box::pin(async move {
            PgProductionOrderRead::report_actor(self, order_id, expected_version).await
        })
    }

    fn operation<'a>(
        &'a mut self,
        operation_id: &'a str,
        specification_id: Option<&'a str>,
    ) -> ProductionOrderFuture<'a, Option<RoutingOperation>, Error> {
        Box::pin(async move {
            PgProductionOrderRead::operation(self, operation_id, specification_id).await
        })
    }

    fn attachment_sets<'a>(
        &'a mut self,
        company: &'a CompanyId,
        attachment_set_ids: &'a [String],
    ) -> ProductionOrderFuture<'a, Vec<AttachmentSetRow>, Error> {
        Box::pin(async move {
            PgProductionOrderRead::attachment_sets(self, company, attachment_set_ids).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_match_the_frozen_native_read_plans() {
        // Exact parity with the frozen plans modulo (a) `?` -> `$n` binds and
        // (b) projection narrowing to the columns the retained application
        // reads. Joins, predicates and ordering are byte-identical.
        let scoped = crate::public::native_command::PLAN_SCOPED_ORDER.sql
            .replace(
                "SELECT o.*,s.output_product_id,s.batch_quantity_milli,",
                "SELECT o.id,o.status,o.version,o.specification_id,o.planned_quantity_milli,s.batch_quantity_milli,o.warehouse_id,o.labor_cost_minor,o.overhead_cost_minor,",
            )
            .replace("o.id=?", "o.id=$1")
            .replace("o.company_id=?", "o.company_id=$2")
            .replace("?::text", "$3::text")
            .replace("o.branch_id=?", "o.branch_id=$3");
        assert_eq!(SCOPED_ORDER_SQL, scoped);
        assert_eq!(
            SPECIFICATION_LINES_SQL,
            crate::public::native_command::PLAN_ORDER_SPECIFICATION_LINES
                .sql
                .replace(
                    "SELECT l.*,p.tracking_mode",
                    "SELECT l.product_id,l.quantity_milli"
                )
                .replace("l.specification_id=?", "l.specification_id=$1")
        );
        assert_eq!(
            REPORT_ACTOR_SQL,
            crate::public::native_command::PLAN_REPORT_ACTOR_VERSION
                .sql
                .replace("order_id=?", "order_id=$1")
                .replace("version=?", "version=$2")
        );
        assert_eq!(
            OPERATION_SQL,
            crate::public::native_command::PLAN_SPECIFICATION_OPERATION
                .sql
                .replace("SELECT *", "SELECT id,ordinal")
                .replace("WHERE id=?", "WHERE id=$1")
                .replace("specification_id=?", "specification_id=$2")
        );
        // Byte-identical to the Files-owned RD_FILES_SET_PURPOSES statement.
        assert_eq!(
            ATTACHMENT_SETS_SQL,
            "SELECT id,purpose_key,component_kind,component_ref FROM attachment_sets WHERE company_id=$1 AND id = ANY(ARRAY(SELECT jsonb_array_elements_text($2::jsonb)))"
        );
    }
}
