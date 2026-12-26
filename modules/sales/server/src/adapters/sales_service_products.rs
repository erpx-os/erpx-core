//! PostgreSQL read adapter for the native Sales service-product list.
//!
//! The caller owns the retained serializable Holding transaction. The query
//! is the owner statement behind the retained `commerce_rd_service_products`
//! read: current-Company service products with no stock tracking, ordered by
//! SKU. It never creates or amends a product row.
use crate::application::sales_service_products::{
    SalesServiceProductReadFuture, SalesServiceProductReadRepository,
};
use crate::domain::sales_service_products::{SalesServiceProductRow, source_invalid};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Owner list statement. `$1` is the current Company; no other scope binds.
pub const LIST_SQL: &str = "SELECT id,sku,name,unit,price_minor,tax_bps,status,version \
     FROM commerce_products WHERE company_id=$1 AND item_type='service' \
     AND tracking_mode='none' ORDER BY sku,id";

async fn serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(
            PersistenceError::new("SALES_SERVICE_PRODUCTS_READ_TRANSACTION_REQUIRED").into(),
        );
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(
            PersistenceError::new("SALES_SERVICE_PRODUCTS_READ_SERIALIZABLE_REQUIRED").into(),
        );
    }
    Ok(())
}

pub struct PgSalesServiceProductRead<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgSalesServiceProductRead<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    pub async fn list(
        &mut self,
        company: &CompanyId,
    ) -> Result<Vec<SalesServiceProductRow>, Error> {
        serializable(&mut *self.connection).await?;
        let rows = sqlx::query(LIST_SQL)
            .bind(company.as_str())
            .fetch_all(&mut *self.connection)
            .await?;
        rows.into_iter()
            .map(|row| {
                Ok(SalesServiceProductRow {
                    id: row.try_get("id")?,
                    sku: row.try_get("sku")?,
                    name: row.try_get("name")?,
                    unit: row.try_get("unit")?,
                    price_minor: row.try_get("price_minor")?,
                    tax_bps: row.try_get("tax_bps")?,
                    status: row
                        .try_get::<Option<String>, _>("status")?
                        .ok_or_else(source_invalid)?,
                    version: row.try_get("version")?,
                })
            })
            .collect()
    }
}

impl SalesServiceProductReadRepository for PgSalesServiceProductRead<'_> {
    type Error = Error;

    fn list<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> SalesServiceProductReadFuture<'a, Vec<SalesServiceProductRow>, Self::Error> {
        Box::pin(async move { PgSalesServiceProductRead::list(self, company).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    #[test]
    fn list_sql_pins_company_and_service_scope() {
        assert!(LIST_SQL.contains("FROM commerce_products WHERE company_id=$1"));
        assert!(LIST_SQL.contains("item_type='service'"));
        assert!(LIST_SQL.contains("tracking_mode='none'"));
        assert!(LIST_SQL.contains("ORDER BY sku,id"));
        assert_eq!(LIST_SQL.matches('$').count(), 1);
    }

    #[test]
    fn source_invalid_is_unavailable() {
        assert_eq!(source_invalid().kind, FailureKind::Unavailable);
    }
}
