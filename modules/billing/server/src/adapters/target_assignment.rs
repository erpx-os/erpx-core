//! PostgreSQL read adapter for the Billing target assignment/price slice.
use crate::application::target_assignment::TargetAssignmentRepository;
use crate::domain::target_assignment::{TargetAssignmentRow, TargetPriceRow};
use erpx_platform_shared_server::public::{BusinessError, HoldingId};
use sqlx::{PgConnection, Row};
use std::future::Future;

// Retained TS owner SQL (adapters/billing_owner_write.rs):
// `billing_rd_target_assignment` and `selected_target_price`.
const ASSIGNMENT_SQL: &str = "SELECT holding_id,effective_month,price_id,mode,\
     service_started_at::text service_started_at \
     FROM billing_target_assignments WHERE holding_id=$1 AND effective_month<=$2 \
     ORDER BY effective_month DESC LIMIT 1";
const ASSIGNED_PRICE_SQL: &str = "SELECT id,effective_month,base_monthly_satang::text base_monthly_satang,\
     included_original_bytes::text included_original_bytes,\
     storage_satang_per_gb_month::text storage_satang_per_gb_month,\
     ai_markup_percent,seat_terms_status,included_seats,\
     seat_monthly_satang::text seat_monthly_satang,storage_allowance_mode,rating_enabled \
     FROM billing_target_prices WHERE id=$1 AND effective_month<=$2";

pub struct PgTargetAssignmentRepository<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgTargetAssignmentRepository<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }
}

impl TargetAssignmentRepository for PgTargetAssignmentRepository<'_> {
    type Error = erpx_platform_runtime_server::public::postgres::PgTransactionError<BusinessError>;

    fn assignment(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> impl Future<Output = Result<Option<TargetAssignmentRow>, Self::Error>> + Send {
        async move {
            let row = sqlx::query(ASSIGNMENT_SQL)
            .bind(holding.as_str())
            .bind(month)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok(TargetAssignmentRow {
                    holding_id: row.try_get("holding_id")?,
                    effective_month: row.try_get("effective_month")?,
                    price_id: row.try_get("price_id")?,
                    mode: row.try_get("mode")?,
                    service_started_at: row.try_get("service_started_at")?,
                })
            })
            .transpose()
        }
    }

    fn assigned_price(
        &mut self,
        price_id: &str,
        month: &str,
    ) -> impl Future<Output = Result<Option<TargetPriceRow>, Self::Error>> + Send {
        async move {
            let row = sqlx::query(ASSIGNED_PRICE_SQL)
            .bind(price_id)
            .bind(month)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok(TargetPriceRow {
                    id: row.try_get("id")?,
                    effective_month: row.try_get("effective_month")?,
                    base_monthly_satang: row.try_get("base_monthly_satang")?,
                    included_original_bytes: row.try_get("included_original_bytes")?,
                    storage_satang_per_gb_month: row.try_get("storage_satang_per_gb_month")?,
                    ai_markup_percent: row.try_get("ai_markup_percent")?,
                    seat_terms_status: row.try_get("seat_terms_status")?,
                    included_seats: row.try_get("included_seats")?,
                    seat_monthly_satang: row.try_get("seat_monthly_satang")?,
                    storage_allowance_mode: row.try_get("storage_allowance_mode")?,
                    rating_enabled: row.try_get("rating_enabled")?,
                })
            })
            .transpose()
        }
    }
}

pub async fn read_target_assignment(
    connection: &mut PgConnection,
    holding: &HoldingId,
    month: &str,
) -> Result<
    crate::domain::target_assignment::TargetAssignmentRead,
    erpx_platform_runtime_server::public::postgres::PgTransactionError<BusinessError>,
> {
    crate::application::target_assignment::read_target_assignment(
        &mut PgTargetAssignmentRepository::new(connection),
        holding,
        month,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    // Retained TS owner SQL (adapters/billing_owner_write.rs):
    // `billing_rd_target_assignment` =
    //   SELECT * FROM billing_target_assignments WHERE holding_id=$1
    //   AND effective_month<=$2 ORDER BY effective_month DESC LIMIT 1
    // `selected_target_price` =
    //   SELECT * FROM billing_target_prices WHERE id=$1 AND effective_month<=$2
    // TS pg returns BIGINT as string and INTEGER as number, so the Rust
    // ::text casts and bare INTEGER/TEXT/BOOLEAN selects keep each row field
    // the same Rust type the TS AssignmentRow/PriceRow carries. The explicit
    // lists are exactly the TS-mapped columns of each SELECT *.
    #[test]
    fn target_assignment_sql_is_exact_ts_billing_rd_target_assignment() {
        assert_eq!(
            ASSIGNMENT_SQL,
            "SELECT holding_id,effective_month,price_id,mode,\
             service_started_at::text service_started_at \
             FROM billing_target_assignments WHERE holding_id=$1 AND effective_month<=$2 \
             ORDER BY effective_month DESC LIMIT 1"
        );
    }

    #[test]
    fn target_assignment_price_sql_is_exact_ts_selected_target_price() {
        assert_eq!(
            ASSIGNED_PRICE_SQL,
            "SELECT id,effective_month,base_monthly_satang::text base_monthly_satang,\
             included_original_bytes::text included_original_bytes,\
             storage_satang_per_gb_month::text storage_satang_per_gb_month,\
             ai_markup_percent,seat_terms_status,included_seats,\
             seat_monthly_satang::text seat_monthly_satang,storage_allowance_mode,rating_enabled \
             FROM billing_target_prices WHERE id=$1 AND effective_month<=$2"
        );
        // TS takes rows[0] with no ORDER BY/LIMIT; id is the primary key.
        assert!(!ASSIGNED_PRICE_SQL.contains("ORDER BY"));
        assert!(!ASSIGNED_PRICE_SQL.contains("LIMIT"));
    }

    #[test]
    fn target_assignment_sql_select_list_is_exactly_the_mapped_columns() {
        let assignment_list = ASSIGNMENT_SQL.split(" FROM ").next().expect("FROM");
        assert_eq!(
            assignment_list,
            "SELECT holding_id,effective_month,price_id,mode,\
             service_started_at::text service_started_at"
        );
        // Unmapped billing_target_assignments columns stay out of the read.
        for column in ["assigned_by", "reason", "created_at"] {
            assert!(!assignment_list.contains(column), "{column}");
        }
        let price_list = ASSIGNED_PRICE_SQL.split(" FROM ").next().expect("FROM");
        assert_eq!(
            price_list,
            "SELECT id,effective_month,base_monthly_satang::text base_monthly_satang,\
             included_original_bytes::text included_original_bytes,\
             storage_satang_per_gb_month::text storage_satang_per_gb_month,\
             ai_markup_percent,seat_terms_status,included_seats,\
             seat_monthly_satang::text seat_monthly_satang,storage_allowance_mode,rating_enabled"
        );
        for column in ["created_at", "created_by"] {
            assert!(!price_list.contains(column), "{column}");
        }
    }

    #[test]
    fn target_assignment_sql_binds_key_then_month_exactly_once() {
        for sql in [ASSIGNMENT_SQL, ASSIGNED_PRICE_SQL] {
            assert_eq!(sql.matches("$1").count(), 1, "{sql}");
            assert_eq!(sql.matches("$2").count(), 1, "{sql}");
            assert!(
                sql.find("$1").expect("$1 bind") < sql.find("$2").expect("$2 bind"),
                "{sql}"
            );
        }
    }
}
