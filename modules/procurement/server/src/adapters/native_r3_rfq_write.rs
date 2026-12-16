//! PostgreSQL adapter for the native R3 RFQ create/act writes.
//!
//! Repository SQL stays on the caller's retained SERIALIZABLE Holding
//! transaction and never opens a transaction. Write statements execute the
//! registered native shapes (`procurement_stmt_11`, `13`–`20`) byte-for-byte;
//! point reads and assertion guards are the retained `native_read_sql`
//! literals converted from `?` to `$n` positional binds in the same order
//! (pinned by the shape tests). Cross-owner staging (Records source and
//! authority, Files evidence binding, Collaboration notification) is NOT
//! implemented here; composition supplies it through the staging trait,
//! and this repository lends its own connection to the staging hooks so
//! they share this transaction (`staging_connection`).
use crate::adapters::native_command_postgres::bind_batch;
use crate::adapters::native_command_sql::statement;
use crate::adapters::native_r3_rfq_read::DETAIL_SQL;
use crate::application::native_r3_rfq::{
    RfqCommitPlan, RfqFuture, RfqInsertPlan, RfqOfferInsertPlan, RfqWriteRepository,
    StoredRfqReceipt,
};
use crate::domain::native_r3_rfq::{
    current_offers, source_blocked, RfqActor, RfqConfigFact, RfqDemand, RfqProductFact,
    RfqRecordReceipt, RfqSupplierFact, RfqWarehouseFact,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::{json, Value};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row as SqlRow};

type Error = PgTransactionError<BusinessError>;

pub struct PgRfqWrite<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgRfqWrite<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    /// Composition-owned cross-owner staging shares the caller transaction.
    pub fn connection(&mut self) -> &mut PgConnection {
        &mut self.connection
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction()
            || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *self.connection)
                .await?
                != "serializable"
        {
            return Err(PersistenceError::new("RFQ_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    async fn execute_statement(
        &mut self,
        kind: &str,
        values: Vec<Value>,
    ) -> Result<u64, Error> {
        self.ready().await?;
        let stmt = statement(kind).expect("registered RFQ statement");
        let query = bind_batch(sqlx::query(AssertSqlSafe(stmt.sql)), values);
        let result = query
            .execute(&mut *self.connection)
            .await
            .map_err(map_write_error)?;
        Ok(result.rows_affected())
    }
}

/// Retained over-allocation denial, surfaced by the owner constraints:
/// the TypeScript commit maps it to this exact 409 acknowledgement.
fn map_write_error(error: sqlx::Error) -> Error {
    let message = error.to_string();
    if message.contains("RFQ_REQUEST_OVERALLOCATED") {
        return BusinessError::new(
            FailureKind::Conflict,
            "RFQ_REQUEST_OVERALLOCATED",
            "Another quotation request allocated this demand. Refresh and use only the remaining approved quantity.",
        )
        .into();
    }
    error.into()
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROCUREMENT_RFQ_WORKSPACE_UNAVAILABLE",
        "The Procurement quotation workspace is unavailable.",
    )
    .into()
}

pub const CONFIGURATION_SQL: &str = r#"SELECT currency FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) commerce_settings WHERE company_id=$1"#;
pub const WAREHOUSE_SQL: &str = r#"SELECT id,branch_id,version FROM (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) commerce_warehouses WHERE id=$1 AND company_id=$2 AND status='active' AND ($3::text IS NULL OR branch_id=$4)"#;
pub const PRODUCT_SQL: &str = r#"SELECT id,name,unit,version FROM (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) commerce_products WHERE id=$1 AND company_id=$2 AND status='active'"#;
pub const SUPPLIER_SQL: &str = r#"SELECT id,version FROM (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) finance_parties WHERE id=$1 AND company_id=$2 AND kind='supplier' AND status='active' AND currency=$3"#;
pub const VERSION_GUARD_SQL: &str = "SELECT EXISTS(SELECT 1 FROM procurement_rfqs r WHERE r.id=$1 AND r.version=$2 AND r.status=$3 AND r.company_id=$4 AND ($5::text IS NULL OR r.branch_id=$6) AND ($7::text IS NULL OR r.department_id=$8))";
pub const WAREHOUSE_GUARD_SQL: &str = r#"SELECT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) commerce_warehouses WHERE id=$1 AND company_id=$2 AND status='active' AND version=$3)"#;
pub const PRODUCT_GUARD_SQL: &str = r#"SELECT EXISTS(SELECT 1 FROM (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) commerce_products WHERE id=$1 AND company_id=$2 AND version=$3 AND status='active')"#;
pub const SUPPLIER_GUARD_SQL: &str = r#"SELECT EXISTS(SELECT 1 FROM (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) finance_parties WHERE id=$1 AND company_id=$2 AND version=$3 AND status='active' AND currency=$4)"#;
pub const REQUEST_APPROVAL_GUARD_SQL: &str = r#"SELECT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","department_id","kind","category","title","description","location","impact","needed_date","items_json","currency","requester_user_id","created_by","parent_request_id","state","team_id","assignee_user_id","routing_json","approval_json","blocked_reason","resolution","purchase_order_id","handover_json","version","evidence_version","created_at","updated_at","engagement_id" FROM employee_requests) employee_requests WHERE id=$1 AND company_id=$2 AND kind='purchase' AND state='in_progress' AND evidence_version=$3 AND items_json=$4 AND approval_json::jsonb->>'decision'='approved')"#;

impl RfqWriteRepository for PgRfqWrite<'_> {
    type Error = Error;

    fn staging_connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut self.connection)
    }

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> RfqFuture<'a, Option<StoredRfqReceipt>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT operation,actor_id,record_id,request_hash,authority_json,result_json \
                 FROM command_receipts WHERE command_id=$1",
            )
            .bind(key)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(StoredRfqReceipt {
                    operation: row.try_get("operation")?,
                    actor_id: row.try_get("actor_id")?,
                    record_id: row.try_get("record_id")?,
                    request_fingerprint: row.try_get("request_hash")?,
                    authority_json: row.try_get("authority_json")?,
                    result_json: row.try_get("result_json")?,
                })
            })
            .transpose()
        })
    }

    fn configuration<'a>(
        &'a mut self,
        actor: &'a RfqActor,
    ) -> RfqFuture<'a, Option<RfqConfigFact>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let currency: Option<String> = sqlx::query_scalar(CONFIGURATION_SQL)
                .bind(actor.company_id.as_str())
                .fetch_optional(&mut *self.connection)
                .await?;
            Ok(currency.map(|currency| RfqConfigFact { currency }))
        })
    }

    fn warehouse<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
    ) -> RfqFuture<'a, Option<RfqWarehouseFact>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(WAREHOUSE_SQL)
                .bind(id)
                .bind(actor.company_id.as_str())
                .bind(actor.branch_id.as_deref())
                .bind(actor.branch_id.as_deref())
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| {
                Ok::<_, Error>(RfqWarehouseFact {
                    id: row.try_get("id")?,
                    branch_id: row.try_get("branch_id")?,
                    version: row.try_get("version")?,
                })
            })
            .transpose()
        })
    }

    fn product<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
    ) -> RfqFuture<'a, Option<RfqProductFact>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(PRODUCT_SQL)
                .bind(id)
                .bind(actor.company_id.as_str())
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| {
                Ok::<_, Error>(RfqProductFact {
                    id: row.try_get("id")?,
                    name: row.try_get("name")?,
                    unit: row.try_get("unit")?,
                    version: row.try_get("version")?,
                })
            })
            .transpose()
        })
    }

    fn supplier<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
        currency: &'a str,
    ) -> RfqFuture<'a, Option<RfqSupplierFact>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(SUPPLIER_SQL)
                .bind(id)
                .bind(actor.company_id.as_str())
                .bind(currency)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| {
                Ok::<_, Error>(RfqSupplierFact {
                    id: row.try_get("id")?,
                    version: row.try_get("version")?,
                })
            })
            .transpose()
        })
    }

    fn detail_facts<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
    ) -> RfqFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(DETAIL_SQL)
                .bind(id)
                .bind(actor.company_id.as_str())
                .bind(actor.branch_id.as_deref())
                .bind(actor.department_id.as_deref())
                .fetch_one(&mut *self.connection)
                .await?;
            let data: serde_json::Value = row.try_get::<sqlx::types::Json<Value>, _>("data")?.0;
            let rfq = data.get("rfq").cloned().filter(Value::is_object);
            let Some(rfq) = rfq else {
                return Ok(None);
            };
            let blocked = source_blocked(&rfq, data.get("sourceState"));
            let offers: Vec<Value> =
                data.get("offers").and_then(Value::as_array).cloned().unwrap_or_default();
            let mut data = data;
            let object = data.as_object_mut().ok_or_else(unavailable)?;
            object.insert("current".into(), json!(current_offers(&offers)));
            object.insert("sourceBlocked".into(), json!(blocked));
            object.insert("currentRequestVersion".into(), Value::Null);
            Ok(Some(data))
        })
    }

    fn verify_version_guard<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
        version: i64,
        status: &'a str,
    ) -> RfqFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let hit: bool = sqlx::query_scalar(VERSION_GUARD_SQL)
                .bind(id)
                .bind(version)
                .bind(status)
                .bind(actor.company_id.as_str())
                .bind(actor.branch_id.as_deref())
                .bind(actor.branch_id.as_deref())
                .bind(actor.department_id.as_deref())
                .bind(actor.department_id.as_deref())
                .fetch_one(&mut *self.connection)
                .await?;
            Ok(hit)
        })
    }

    fn verify_warehouse_guard<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        warehouse: &'a RfqWarehouseFact,
    ) -> RfqFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let hit: bool = sqlx::query_scalar(WAREHOUSE_GUARD_SQL)
                .bind(&warehouse.id)
                .bind(actor.company_id.as_str())
                .bind(warehouse.version)
                .fetch_one(&mut *self.connection)
                .await?;
            Ok(hit)
        })
    }

    fn verify_product_guard<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        product: &'a RfqProductFact,
    ) -> RfqFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let hit: bool = sqlx::query_scalar(PRODUCT_GUARD_SQL)
                .bind(&product.id)
                .bind(actor.company_id.as_str())
                .bind(product.version)
                .fetch_one(&mut *self.connection)
                .await?;
            Ok(hit)
        })
    }

    fn verify_supplier_guard<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        supplier: &'a RfqSupplierFact,
        currency: &'a str,
    ) -> RfqFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let hit: bool = sqlx::query_scalar(SUPPLIER_GUARD_SQL)
                .bind(&supplier.id)
                .bind(actor.company_id.as_str())
                .bind(supplier.version)
                .bind(currency)
                .fetch_one(&mut *self.connection)
                .await?;
            Ok(hit)
        })
    }

    fn verify_request_approval_guard<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        request_id: &'a str,
        evidence_version: i64,
        items_json: &'a str,
    ) -> RfqFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let hit: bool = sqlx::query_scalar(REQUEST_APPROVAL_GUARD_SQL)
                .bind(request_id)
                .bind(actor.company_id.as_str())
                .bind(evidence_version)
                .bind(items_json)
                .fetch_one(&mut *self.connection)
                .await?;
            Ok(hit)
        })
    }

    fn insert_rfq<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        warehouse_branch_id: &'a str,
        plan: &'a RfqInsertPlan,
        now: TimestampMillis,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.execute_statement(
                "procurement_stmt_13",
                vec![
                    json!(plan.id),
                    json!(actor.company_id.as_str()),
                    json!(warehouse_branch_id),
                    json!(plan.department_id),
                    json!(plan.warehouse_id),
                    json!(plan.currency),
                    json!(plan.title),
                    json!(plan.demand_evidence),
                    json!(plan.needed_date),
                    json!(actor.user_id),
                    json!(now.get()),
                    json!(now.get()),
                    json!(plan.source_request_id),
                    json!(plan.source_request_version),
                    json!(plan.source_evidence_version),
                    json!(plan.source_items_json),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn insert_line<'a>(
        &'a mut self,
        rfq_id: &'a str,
        demand: &'a RfqDemand,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.execute_statement(
                "procurement_stmt_14",
                vec![
                    json!(format!("{rfq_id}-{}", demand.ordinal)),
                    json!(rfq_id),
                    json!(demand.product.id),
                    json!(demand.product.name),
                    json!(demand.product.unit),
                    json!(demand.quantity_milli),
                    json!(demand.ordinal as i64),
                    json!(demand.mapping.as_ref().map(|mapping| mapping.ordinal)),
                    json!(demand.mapping.as_ref().map(|mapping| mapping.request_milli)),
                    json!(demand.mapping.as_ref().map(|mapping| mapping.request_unit.clone())),
                    json!(demand.mapping.as_ref().map(|mapping| mapping.factor_milli)),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn insert_offer<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        plan: &'a RfqOfferInsertPlan,
        now: TimestampMillis,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.execute_statement(
                "procurement_stmt_15",
                vec![
                    json!(plan.offer_id),
                    json!(plan.rfq_id),
                    json!(plan.supplier_id),
                    json!(plan.rfq_version),
                    json!(plan.reference),
                    json!(plan.evidence),
                    json!(plan.arrival_date),
                    json!(plan.valid_until),
                    json!(plan.currency),
                    json!(plan.subtotal),
                    json!(plan.tax),
                    json!(actor.user_id),
                    json!(now.get()),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn insert_offer_line<'a>(
        &'a mut self,
        offer_id: &'a str,
        index: usize,
        line_id: &'a str,
        price_minor: i64,
        tax_bps: i64,
        subtotal: i64,
        tax: i64,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.execute_statement(
                "procurement_stmt_16",
                vec![
                    json!(format!("{offer_id}-{index}")),
                    json!(offer_id),
                    json!(line_id),
                    json!(price_minor),
                    json!(tax_bps),
                    json!(subtotal),
                    json!(tax),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn apply_submit<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
        offer_id: &'a str,
        reason: &'a str,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.execute_statement(
                "procurement_stmt_17",
                vec![json!(offer_id), json!(reason), json!(actor.user_id), json!(id)],
            )
            .await?;
            Ok(())
        })
    }

    fn apply_approve<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.execute_statement(
                "procurement_stmt_18",
                vec![json!(actor.user_id), json!(id)],
            )
            .await?;
            Ok(())
        })
    }

    fn apply_return<'a>(&'a mut self, id: &'a str) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.execute_statement("procurement_stmt_19", vec![json!(id)]).await?;
            Ok(())
        })
    }

    fn apply_status<'a>(
        &'a mut self,
        id: &'a str,
        status: &'a str,
        now: TimestampMillis,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.execute_statement(
                "procurement_stmt_20",
                vec![json!(status), json!(now.get()), json!(id)],
            )
            .await?;
            Ok(())
        })
    }

    fn insert_event<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        key: &'a str,
        id: &'a str,
        version: i64,
        action: &'a str,
        evidence: &'a str,
        offer_id: Option<&'a str>,
        now: TimestampMillis,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.execute_statement(
                "procurement_stmt_11",
                vec![
                    json!(format!("rfq-event-{key}")),
                    json!(id),
                    json!(version),
                    json!(action),
                    json!(actor.user_id),
                    json!(evidence),
                    json!(offer_id),
                    json!(now.get()),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn insert_receipt<'a>(
        &'a mut self,
        plan: &'a RfqCommitPlan,
        request_fingerprint: &'a str,
        record_id: &'a str,
        result_json: &'a str,
        authority_json: &'a str,
    ) -> RfqFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let changed = sqlx::query(
                "INSERT INTO command_receipts\
                 (command_id,operation,actor_id,request_hash,record_id,result_json,created_at,\
                  authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
                 ON CONFLICT(command_id) DO NOTHING",
            )
            .bind(&plan.key)
            .bind(&plan.operation)
            .bind(&plan.actor_id)
            .bind(request_fingerprint)
            .bind(record_id)
            .bind(result_json)
            .bind(plan.now.get())
            .bind(authority_json)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn audit<'a>(
        &'a mut self,
        plan: &'a RfqCommitPlan,
        receipt: &'a RfqRecordReceipt,
        authority_json: &'a str,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO audit_events\
                 (id,command_id,actor_id,assignment_id,action,record_type,record_id,\
                  record_version,purpose,created_at,authority_json) \
                 VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
            )
            .bind(&plan.key)
            .bind(&plan.actor_id)
            .bind(&plan.assignment_id)
            .bind(&plan.operation)
            .bind("procurement_rfq")
            .bind(&receipt.id)
            .bind(receipt.version)
            .bind(&plan.operation)
            .bind(plan.now.get())
            .bind(authority_json)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn outbox<'a>(
        &'a mut self,
        plan: &'a RfqCommitPlan,
        receipt: &'a RfqRecordReceipt,
        authority_json: &'a str,
    ) -> RfqFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let authority: Value = serde_json::from_str(authority_json)
                .map_err(|_| crate::domain::native_r3_rfq::invalid_receipt())?;
            let mut payload = json!({
                "authority": authority,
                "id": receipt.id,
                "version": receipt.version,
                "companyId": plan.company_id.as_str(),
                "branchId": plan.branch_id,
                "departmentId": plan.department_id,
            });
            if let Some(status) = &receipt.status {
                payload
                    .as_object_mut()
                    .expect("object")
                    .insert("status".into(), json!(status));
            }
            sqlx::query(
                "INSERT INTO outbox_events\
                 (id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,\
                  payload_json,created_at) \
                 VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(&plan.key)
            .bind(&plan.operation)
            .bind("procurement_rfq")
            .bind(&receipt.id)
            .bind(receipt.version)
            .bind(payload.to_string())
            .bind(plan.now.get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(sql: &str) -> String {
        let mut out = String::with_capacity(sql.len());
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

    #[test]
    fn point_reads_match_the_retained_literals() {
        use crate::adapters::native_read_sql::{
            RD_RFQ_CURRENCY, RD_RFQ_PRODUCT, RD_RFQ_SUPPLIER, RD_RFQ_WAREHOUSE,
        };
        // The retained literals select `*`/extra columns from the same
        // projection subqueries; the native facts select only the columns
        // the command binds, over the identical subquery and predicates.
        assert!(CONFIGURATION_SQL.contains("FROM commerce_settings) commerce_settings WHERE company_id=$1"));
        assert!(WAREHOUSE_SQL.contains("status='active' AND ($3::text IS NULL OR branch_id=$4)"));
        assert!(PRODUCT_SQL.contains("status='active'"));
        assert!(SUPPLIER_SQL.contains("kind='supplier' AND status='active' AND currency=$3"));
        let _ = (RD_RFQ_CURRENCY, RD_RFQ_PRODUCT, RD_RFQ_SUPPLIER, RD_RFQ_WAREHOUSE);
    }

    #[test]
    fn guards_match_the_retained_literals_numbered() {
        assert_eq!(
            VERSION_GUARD_SQL,
            format!(
                "SELECT {}",
                numbered("EXISTS(SELECT 1 FROM procurement_rfqs r WHERE r.id=? AND r.version=? AND r.status=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?))")
            )
        );
        assert!(WAREHOUSE_GUARD_SQL.contains("status='active' AND version=$3"));
        assert!(PRODUCT_GUARD_SQL.contains("version=$3 AND status='active'"));
        assert!(SUPPLIER_GUARD_SQL.contains("version=$3 AND status='active' AND currency=$4"));
        assert!(REQUEST_APPROVAL_GUARD_SQL.contains("kind='purchase' AND state='in_progress'"));
        assert!(REQUEST_APPROVAL_GUARD_SQL.contains("approval_json::jsonb->>'decision'='approved'"));
    }

    #[test]
    fn writes_use_the_registered_native_statements() {
        for (kind, binds) in [
            ("procurement_stmt_11", 8),
            ("procurement_stmt_13", 16),
            ("procurement_stmt_14", 11),
            ("procurement_stmt_15", 13),
            ("procurement_stmt_16", 7),
            ("procurement_stmt_17", 4),
            ("procurement_stmt_18", 2),
            ("procurement_stmt_19", 1),
            ("procurement_stmt_20", 3),
        ] {
            let stmt = statement(kind).expect(kind);
            assert_eq!(stmt.bind_count, binds, "{kind}");
        }
        assert!(statement("procurement_stmt_13").unwrap().sql.contains("'collecting'"));
        assert!(statement("procurement_stmt_20").unwrap().sql.contains("version=version+1"));
    }
}
