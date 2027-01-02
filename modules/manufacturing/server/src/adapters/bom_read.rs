//! PostgreSQL read adapter for the native Manufacturing BOM register.
//!
//! The caller owns the retained serializable Holding transaction. The queries
//! read only Manufacturing-owned specification, component-line, routing and
//! resource relations; Commerce product labels and other owner facts are not
//! joined here. No specification, line, operation or resource row is created,
//! reviewed or deleted by this read.
use crate::application::bom::{BomReadFuture, BomReadRepository};
use crate::domain::bom::{
    BomLine, BomOperation, BomRegister, BomSpecification, MAX_LINES_PER_SPECIFICATION,
    MAX_OPERATIONS_PER_SPECIFICATION, MAX_SPECIFICATIONS,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use sqlx::{Connection, PgConnection, Row};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;

const SPECIFICATIONS_SQL: &str = "SELECT id,company_id,name,mode,output_product_id,batch_quantity_milli,\
 expected_yield_bps,status,created_by,reviewed_by,version,created_at,updated_at \
 FROM manufacturing_specifications \
 WHERE company_id=$1 ORDER BY updated_at DESC,id DESC LIMIT $2";

const SPECIFICATION_LINES_SQL: &str = "SELECT line.id,line.specification_id,line.product_id,line.quantity_milli,\
 line.substitution_group,line.ordinal \
 FROM manufacturing_specification_lines line \
 JOIN manufacturing_specifications specification \
   ON specification.id=line.specification_id \
 WHERE specification.company_id=$1 \
 ORDER BY line.specification_id,line.ordinal,line.id LIMIT $2";

const SPECIFICATION_OPERATIONS_SQL: &str = "SELECT operation.id,operation.specification_id,operation.resource_id,\
 resource.name AS resource_name,operation.name,operation.setup_minutes,\
 operation.run_minutes_per_batch,operation.ordinal \
 FROM manufacturing_specification_operations operation \
 JOIN manufacturing_specifications specification \
   ON specification.id=operation.specification_id \
 LEFT JOIN production_resources resource ON resource.id=operation.resource_id \
   AND resource.company_id=specification.company_id \
 WHERE specification.company_id=$1 \
 ORDER BY operation.specification_id,operation.ordinal,operation.id LIMIT $2";

const SPECIFICATION_BY_ID_SQL: &str = "SELECT id,company_id,name,mode,output_product_id,batch_quantity_milli,\
 expected_yield_bps,status,created_by,reviewed_by,version,created_at,updated_at \
 FROM manufacturing_specifications \
 WHERE id=$1 AND company_id=$2 LIMIT 2";

const SPECIFICATION_LINES_BY_ID_SQL: &str = "SELECT line.id,line.specification_id,line.product_id,line.quantity_milli,\
 line.substitution_group,line.ordinal \
 FROM manufacturing_specification_lines line \
 JOIN manufacturing_specifications specification \
   ON specification.id=line.specification_id \
 WHERE line.specification_id=$1 AND specification.company_id=$2 \
 ORDER BY line.ordinal,line.id LIMIT $3";

const SPECIFICATION_OPERATIONS_BY_ID_SQL: &str = "SELECT operation.id,operation.specification_id,operation.resource_id,\
 resource.name AS resource_name,operation.name,operation.setup_minutes,\
 operation.run_minutes_per_batch,operation.ordinal \
 FROM manufacturing_specification_operations operation \
 JOIN manufacturing_specifications specification \
   ON specification.id=operation.specification_id \
 LEFT JOIN production_resources resource ON resource.id=operation.resource_id \
   AND resource.company_id=specification.company_id \
 WHERE operation.specification_id=$1 AND specification.company_id=$2 \
 ORDER BY operation.ordinal,operation.id LIMIT $3";

async fn serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("MANUFACTURING_BOM_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("MANUFACTURING_BOM_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn required_resource_name(value: Option<String>) -> Result<String, Error> {
    value.ok_or_else(|| PersistenceError::new("MANUFACTURING_BOM_SOURCE_INVALID").into())
}

pub struct PgBomRead<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgBomRead<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    pub async fn register(&mut self, company: &CompanyId) -> Result<BomRegister, Error> {
        serializable(&mut *self.connection).await?;

        let specification_rows = sqlx::query(SPECIFICATIONS_SQL)
            .bind(company.as_str())
            .bind(MAX_SPECIFICATIONS as i64 + 1)
            .fetch_all(&mut *self.connection)
            .await?;

        let line_rows = sqlx::query(SPECIFICATION_LINES_SQL)
            .bind(company.as_str())
            .bind(MAX_LINES_PER_SPECIFICATION as i64 * MAX_SPECIFICATIONS as i64 + 1)
            .fetch_all(&mut *self.connection)
            .await?;

        let operation_rows = sqlx::query(SPECIFICATION_OPERATIONS_SQL)
            .bind(company.as_str())
            .bind(MAX_OPERATIONS_PER_SPECIFICATION as i64 * MAX_SPECIFICATIONS as i64 + 1)
            .fetch_all(&mut *self.connection)
            .await?;

        let mut lines: BTreeMap<String, Vec<BomLine>> = BTreeMap::new();
        for row in line_rows {
            let specification_id: String = row.try_get("specification_id")?;
            lines.entry(specification_id).or_default().push(BomLine {
                id: row.try_get("id")?,
                specification_id: row.try_get("specification_id")?,
                product_id: row.try_get("product_id")?,
                quantity_milli: row.try_get("quantity_milli")?,
                substitution_group: row.try_get("substitution_group")?,
                ordinal: row.try_get("ordinal")?,
            });
        }

        let mut operations: BTreeMap<String, Vec<BomOperation>> = BTreeMap::new();
        for row in operation_rows {
            let specification_id: String = row.try_get("specification_id")?;
            let resource_name: Option<String> = row.try_get("resource_name")?;
            operations
                .entry(specification_id)
                .or_default()
                .push(BomOperation {
                    id: row.try_get("id")?,
                    specification_id: row.try_get("specification_id")?,
                    resource_id: row.try_get("resource_id")?,
                    resource_name: required_resource_name(resource_name)?,
                    name: row.try_get("name")?,
                    setup_minutes: row.try_get("setup_minutes")?,
                    run_minutes_per_batch: row.try_get("run_minutes_per_batch")?,
                    ordinal: row.try_get("ordinal")?,
                });
        }

        let specifications = specification_rows
            .into_iter()
            .map(|row| {
                let id: String = row.try_get("id")?;
                Ok(BomSpecification {
                    lines: lines.remove(&id).unwrap_or_default(),
                    operations: operations.remove(&id).unwrap_or_default(),
                    id,
                    company_id: row.try_get("company_id")?,
                    name: row.try_get("name")?,
                    mode: row.try_get("mode")?,
                    output_product_id: row.try_get("output_product_id")?,
                    batch_quantity_milli: row.try_get("batch_quantity_milli")?,
                    expected_yield_bps: row.try_get("expected_yield_bps")?,
                    status: row.try_get("status")?,
                    created_by: row.try_get("created_by")?,
                    reviewed_by: row.try_get("reviewed_by")?,
                    version: row.try_get("version")?,
                    created_at: row.try_get("created_at")?,
                    updated_at: row.try_get("updated_at")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;

        Ok(BomRegister { specifications })
    }

    pub async fn specification_by_id(
        &mut self,
        company: &CompanyId,
        id: &str,
    ) -> Result<Option<BomSpecification>, Error> {
        serializable(&mut *self.connection).await?;

        let specification_rows = sqlx::query(SPECIFICATION_BY_ID_SQL)
            .bind(id)
            .bind(company.as_str())
            .fetch_all(&mut *self.connection)
            .await?;
        if specification_rows.len() > 1 {
            return Err(PersistenceError::new("MANUFACTURING_BOM_SPECIFICATION_DUPLICATE").into());
        }
        let Some(row) = specification_rows.into_iter().next() else {
            return Ok(None);
        };

        let line_rows = sqlx::query(SPECIFICATION_LINES_BY_ID_SQL)
            .bind(id)
            .bind(company.as_str())
            .bind(MAX_LINES_PER_SPECIFICATION as i64 + 1)
            .fetch_all(&mut *self.connection)
            .await?;
        let lines = line_rows
            .into_iter()
            .map(|row| {
                Ok(BomLine {
                    id: row.try_get("id")?,
                    specification_id: row.try_get("specification_id")?,
                    product_id: row.try_get("product_id")?,
                    quantity_milli: row.try_get("quantity_milli")?,
                    substitution_group: row.try_get("substitution_group")?,
                    ordinal: row.try_get("ordinal")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;

        let operation_rows = sqlx::query(SPECIFICATION_OPERATIONS_BY_ID_SQL)
            .bind(id)
            .bind(company.as_str())
            .bind(MAX_OPERATIONS_PER_SPECIFICATION as i64 + 1)
            .fetch_all(&mut *self.connection)
            .await?;
        let mut operations = Vec::new();
        for row in operation_rows {
            let resource_name: Option<String> = row.try_get("resource_name")?;
            operations.push(BomOperation {
                id: row.try_get("id")?,
                specification_id: row.try_get("specification_id")?,
                resource_id: row.try_get("resource_id")?,
                resource_name: required_resource_name(resource_name)?,
                name: row.try_get("name")?,
                setup_minutes: row.try_get("setup_minutes")?,
                run_minutes_per_batch: row.try_get("run_minutes_per_batch")?,
                ordinal: row.try_get("ordinal")?,
            });
        }

        Ok(Some(BomSpecification {
            lines,
            operations,
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            name: row.try_get("name")?,
            mode: row.try_get("mode")?,
            output_product_id: row.try_get("output_product_id")?,
            batch_quantity_milli: row.try_get("batch_quantity_milli")?,
            expected_yield_bps: row.try_get("expected_yield_bps")?,
            status: row.try_get("status")?,
            created_by: row.try_get("created_by")?,
            reviewed_by: row.try_get("reviewed_by")?,
            version: row.try_get("version")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        }))
    }
}

impl BomReadRepository for PgBomRead<'_> {
    type Error = Error;

    fn specifications<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> BomReadFuture<'a, Vec<BomSpecification>, Self::Error> {
        Box::pin(async move { Ok(PgBomRead::register(self, company).await?.specifications) })
    }

    fn specification<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> BomReadFuture<'a, Option<BomSpecification>, Self::Error> {
        Box::pin(async move { PgBomRead::specification_by_id(self, company, id).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Retained TS companion (`native-manufacturing-bom.ts`) bounds: 200
    // specifications, 100 lines and 50 operations per specification. Each
    // adapter LIMIT is that bound plus the +1 sentinel that lets
    // `validate_register` report the limit instead of a truncated read.

    #[test]
    fn bom_read_specifications_sql_matches_retained_company_register() {
        assert_eq!(
            SPECIFICATIONS_SQL,
            "SELECT id,company_id,name,mode,output_product_id,batch_quantity_milli,\
             expected_yield_bps,status,created_by,reviewed_by,version,created_at,updated_at \
             FROM manufacturing_specifications \
             WHERE company_id=$1 ORDER BY updated_at DESC,id DESC LIMIT $2"
        );
        assert_eq!(MAX_SPECIFICATIONS, 200);
        assert_eq!(MAX_SPECIFICATIONS as i64 + 1, 201);
    }

    #[test]
    fn bom_read_lines_sql_is_company_scoped_and_ordinal_ordered() {
        assert_eq!(
            SPECIFICATION_LINES_SQL,
            "SELECT line.id,line.specification_id,line.product_id,line.quantity_milli,\
             line.substitution_group,line.ordinal \
             FROM manufacturing_specification_lines line \
             JOIN manufacturing_specifications specification \
               ON specification.id=line.specification_id \
             WHERE specification.company_id=$1 \
             ORDER BY line.specification_id,line.ordinal,line.id LIMIT $2"
        );
        assert_eq!(MAX_LINES_PER_SPECIFICATION, 100);
        assert_eq!(
            MAX_LINES_PER_SPECIFICATION as i64 * MAX_SPECIFICATIONS as i64 + 1,
            20_001
        );
    }

    #[test]
    fn bom_read_operations_sql_joins_resource_name_like_retained_detail() {
        assert_eq!(
            SPECIFICATION_OPERATIONS_SQL,
            "SELECT operation.id,operation.specification_id,operation.resource_id,\
             resource.name AS resource_name,operation.name,operation.setup_minutes,\
             operation.run_minutes_per_batch,operation.ordinal \
             FROM manufacturing_specification_operations operation \
             JOIN manufacturing_specifications specification \
               ON specification.id=operation.specification_id \
             LEFT JOIN production_resources resource ON resource.id=operation.resource_id \
               AND resource.company_id=specification.company_id \
             WHERE specification.company_id=$1 \
             ORDER BY operation.specification_id,operation.ordinal,operation.id LIMIT $2"
        );
        assert_eq!(MAX_OPERATIONS_PER_SPECIFICATION, 50);
        assert_eq!(
            MAX_OPERATIONS_PER_SPECIFICATION as i64 * MAX_SPECIFICATIONS as i64 + 1,
            10_001
        );
    }

    #[test]
    fn bom_read_queries_are_owner_reads_without_foreign_joins_or_writes() {
        for sql in [
            SPECIFICATIONS_SQL,
            SPECIFICATION_LINES_SQL,
            SPECIFICATION_OPERATIONS_SQL,
        ] {
            assert!(sql.starts_with("SELECT "), "{sql}");
            assert!(!sql.contains("commerce_products"), "{sql}");
            for write in ["INSERT", "UPDATE", "DELETE", "LOCK "] {
                assert!(!sql.contains(write), "{sql}");
            }
        }
        assert!(SPECIFICATIONS_SQL.contains("WHERE company_id=$1"));
        assert!(SPECIFICATION_LINES_SQL.contains("WHERE specification.company_id=$1"));
        assert!(SPECIFICATION_OPERATIONS_SQL.contains("WHERE specification.company_id=$1"));
        assert!(
            SPECIFICATION_OPERATIONS_SQL
                .contains("AND resource.company_id=specification.company_id")
        );
        assert!(
            SPECIFICATION_OPERATIONS_SQL
                .contains("LEFT JOIN production_resources resource ON")
        );
    }

    #[test]
    fn bom_by_id_queries_are_company_scoped_and_bounded() {
        assert!(SPECIFICATION_BY_ID_SQL.contains("WHERE id=$1 AND company_id=$2 LIMIT 2"));
        assert!(
            SPECIFICATION_LINES_BY_ID_SQL
                .contains("WHERE line.specification_id=$1 AND specification.company_id=$2")
        );
        assert!(SPECIFICATION_LINES_BY_ID_SQL.contains("LIMIT $3"));
        assert!(
            SPECIFICATION_OPERATIONS_BY_ID_SQL
                .contains("AND resource.company_id=specification.company_id")
        );
        assert!(
            SPECIFICATION_OPERATIONS_BY_ID_SQL
                .contains("LEFT JOIN production_resources resource ON")
        );
        assert!(
            SPECIFICATION_OPERATIONS_BY_ID_SQL
                .contains("WHERE operation.specification_id=$1 AND specification.company_id=$2")
        );
        assert!(SPECIFICATION_OPERATIONS_BY_ID_SQL.contains("LIMIT $3"));
        assert_eq!(MAX_LINES_PER_SPECIFICATION as i64 + 1, 101);
        assert_eq!(MAX_OPERATIONS_PER_SPECIFICATION as i64 + 1, 51);
        for sql in [
            SPECIFICATION_BY_ID_SQL,
            SPECIFICATION_LINES_BY_ID_SQL,
            SPECIFICATION_OPERATIONS_BY_ID_SQL,
        ] {
            assert!(sql.starts_with("SELECT "), "{sql}");
            for write in ["INSERT", "UPDATE", "DELETE"] {
                assert!(!sql.contains(write), "{sql}");
            }
        }
    }

    #[test]
    fn bom_read_missing_resource_name_fails_closed() {
        assert_eq!(
            required_resource_name(Some("Assembly line".into())).unwrap(),
            "Assembly line"
        );
        let error = required_resource_name(None).unwrap_err();
        match error {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.code, "MANUFACTURING_BOM_SOURCE_INVALID")
            }
            other => panic!("expected a persistence guard, got {other:?}"),
        }
    }
}
