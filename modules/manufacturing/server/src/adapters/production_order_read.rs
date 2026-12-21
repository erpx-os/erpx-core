use crate::application::production_order_read::{
    ProductionOrderReadFuture, ProductionOrderReadRepository,
};
use crate::domain::bom::BomActor;
use crate::domain::production_order_read::{
    MAX_ORDERS, ORDER_BY_ID_SQL, ORDERS_SQL, ProductionOrderRow, limit_exceeded,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

async fn ready(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("MANUFACTURING_ORDER_READ_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("MANUFACTURING_ORDER_READ_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn map_row(row: sqlx::postgres::PgRow) -> Result<ProductionOrderRow, Error> {
    let mapped = (|| -> Result<ProductionOrderRow, sqlx::Error> {
        Ok(ProductionOrderRow {
            id: row.try_get("id")?,
            specification_id: row.try_get("specification_id")?,
            specification_version: row.try_get("specification_version")?,
            specification_name: row.try_get("specification_name")?,
            planned_quantity_milli: row.try_get("planned_quantity_milli")?,
            status: row.try_get("status")?,
            version: row.try_get("version")?,
            warehouse_id: row.try_get("warehouse_id")?,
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

pub struct PgProductionOrderRead<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgProductionOrderRead<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    pub async fn read_orders(
        &mut self,
        actor: &BomActor,
    ) -> Result<Vec<ProductionOrderRow>, Error> {
        ready(&mut *self.connection).await?;
        let branch = actor.branch_id.as_ref().map(|value| value.as_str());
        let rows = sqlx::query(ORDERS_SQL)
            .bind(actor.company_id.as_str())
            .bind(branch)
            .bind(MAX_ORDERS as i64 + 1)
            .fetch_all(&mut *self.connection)
            .await?;
        if rows.len() > MAX_ORDERS {
            return Err(limit_exceeded().into());
        }
        rows.into_iter().map(map_row).collect()
    }

    pub async fn read_order(
        &mut self,
        actor: &BomActor,
        id: &str,
    ) -> Result<Option<ProductionOrderRow>, Error> {
        ready(&mut *self.connection).await?;
        let branch = actor.branch_id.as_ref().map(|value| value.as_str());
        let rows = sqlx::query(ORDER_BY_ID_SQL)
            .bind(id)
            .bind(actor.company_id.as_str())
            .bind(branch)
            .fetch_all(&mut *self.connection)
            .await?;
        if rows.len() > 1 {
            return Err(PersistenceError::new("MANUFACTURING_ORDER_READ_DUPLICATE").into());
        }
        rows.into_iter()
            .map(map_row)
            .collect::<Result<Vec<_>, Error>>()
            .map(|mut rows| rows.pop())
    }
}

impl ProductionOrderReadRepository for PgProductionOrderRead<'_> {
    type Error = Error;

    fn orders<'a>(
        &'a mut self,
        actor: &'a BomActor,
    ) -> ProductionOrderReadFuture<'a, Vec<ProductionOrderRow>, Error> {
        Box::pin(async move { self.read_orders(actor).await })
    }

    fn order<'a>(
        &'a mut self,
        actor: &'a BomActor,
        id: &'a str,
    ) -> ProductionOrderReadFuture<'a, Option<ProductionOrderRow>, Error> {
        Box::pin(async move { self.read_order(actor, id).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_sql_is_the_scoped_owner_projection() {
        assert!(
            ORDERS_SQL.contains("FROM manufacturing_orders o JOIN manufacturing_specifications s")
        );
        assert!(ORDERS_SQL.contains("o.company_id=$1"));
        assert!(ORDER_BY_ID_SQL.contains("o.id=$1"));
        assert!(ORDER_BY_ID_SQL.contains("LIMIT 2"));
        for sql in [ORDERS_SQL, ORDER_BY_ID_SQL] {
            assert!(!sql.contains(';'), "{sql}");
            for write in ["INSERT", "UPDATE ", "DELETE"] {
                assert!(!sql.contains(write), "{sql}");
            }
        }
        assert_eq!(
            crate::domain::production_order_read::source_invalid().code,
            "MANUFACTURING_ORDER_READ_SOURCE_INVALID"
        );
    }
}
