//! Owner-local source-request reads for Workflow flow resolution.
//!
//! Exact Rust ports of the retained TypeScript Records reads the
//! invoice branch of `definitions()` awaits
//! (`adapters/workflow-flow-routing-facts.ts`):
//!
//! - `readDefinitionsRequest(source_id, company_id)`: the employee
//!   request linked through the fulfillment (`commerce_fulfillment`
//!   source), via the registered
//!   `records_rd_flow_routing_definitions_request` plan — its
//!   requester/creator feed the invoice branch's accountant/payer
//!   exclusions and `approval_json` yields the saved spending route
//!   (its `spendingPolicy` snapshot selects `spendingUsers` over the
//!   role pools).
//! - `readWorkflowRequests(companyId)`: the same fixed join for the
//!   whole company, via `records_rd_flow_routing_workflow_requests`
//!   (the shared-references snapshot path).
//!
//! All SQL is the crate's registered native read plans
//! (`native_records_read_sql`), renumbered `?` -> `$n` in bind order;
//! no statement text is retyped here. A null `source_id` binds SQL
//! null exactly like the retained call, so it matches no row.
use crate::adapters::native_records_read_sql::{
    RD_FLOW_ROUTING_DEFINITIONS_REQUEST, RD_FLOW_ROUTING_WORKFLOW_REQUESTS, read_statement,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{PgConnection, Row};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// One `readDefinitionsRequest` row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefinitionsRequestFact {
    pub requester_user_id: String,
    pub created_by: String,
    pub approval_json: Option<String>,
}

/// One `readWorkflowRequests` row (the same join, company-wide).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkflowRequestFact {
    pub source_id: String,
    pub requester_user_id: String,
    pub created_by: String,
    pub approval_json: Option<String>,
}

fn plan_sql(kind: &str) -> String {
    let statement =
        read_statement(kind).expect("flow routing request statement must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} plan bind count drift"
    );
    let mut out = String::with_capacity(statement.sql.len() + 8);
    let mut index = 0_usize;
    for ch in statement.sql.chars() {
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

fn text_of(row: &sqlx::postgres::PgRow, name: &str) -> String {
    if let Ok(Some(value)) = row.try_get::<Option<String>, _>(name) {
        return value;
    }
    if let Ok(Some(value)) = row.try_get::<Option<serde_json::Value>, _>(name) {
        return match value {
            serde_json::Value::String(text) => text,
            other => other.to_string(),
        };
    }
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(name) {
        return value.to_string();
    }
    String::new()
}

fn definitions_request(row: &sqlx::postgres::PgRow) -> DefinitionsRequestFact {
    DefinitionsRequestFact {
        requester_user_id: text_of(row, "requester_user_id"),
        created_by: text_of(row, "created_by"),
        approval_json: row
            .try_get::<Option<String>, _>("approval_json")
            .ok()
            .flatten(),
    }
}

/// Retained `readDefinitionsRequest(source_id, company_id)`.
pub async fn read_definitions_request(
    connection: &mut PgConnection,
    company_id: &str,
    source_id: Option<&str>,
) -> TxResult<Option<DefinitionsRequestFact>> {
    let row = sqlx::query(sqlx::AssertSqlSafe(plan_sql(
        RD_FLOW_ROUTING_DEFINITIONS_REQUEST,
    )))
    .bind(source_id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await?;
    Ok(row.as_ref().map(definitions_request))
}

/// Retained `readWorkflowRequests(companyId)`.
pub async fn read_workflow_requests(
    connection: &mut PgConnection,
    company_id: &str,
) -> TxResult<Vec<WorkflowRequestFact>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(plan_sql(
        RD_FLOW_ROUTING_WORKFLOW_REQUESTS,
    )))
    .bind(company_id)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows
        .iter()
        .map(|row| WorkflowRequestFact {
            source_id: text_of(row, "source_id"),
            requester_user_id: text_of(row, "requester_user_id"),
            created_by: text_of(row, "created_by"),
            approval_json: row
                .try_get::<Option<String>, _>("approval_json")
                .ok()
                .flatten(),
        })
        .collect())
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES \
             ('company','company','main-company','Company',NULL,'company',NULL),\
             ('other-co','company','other-company','Other company',NULL,'other-co',NULL),\
             ('branch-1','branch','main','Main branch',NULL,'company',NULL);\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES \
             ('wh-1','company','branch-1','WH-1','Main warehouse');\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party-1','company','customer','C-1','Customer One','THB',0,0),\
             ('party-2','other-co','customer','C-2','Customer Two','THB',0,0);\
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,source_id,version,created_by,approved_by,created_at,updated_at) VALUES \
             ('order-1','company','branch-1','dept-1','purchase','PO-1','party-1','wh-1','THB','2026-01-01','2026-02-01','', 'confirmed',10000,0,NULL,1,'order-creator',NULL,1,1),\
             ('order-2','other-co','branch-1','dept-1','purchase','PO-2','party-1','wh-1','THB','2026-01-01','2026-02-01','', 'confirmed',10000,0,NULL,1,'order-creator',NULL,1,1);\
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,journal_id,invoice_id,version) VALUES \
             ('fulfillment-1','order-1','F1','2026-01-15','ful-creator',1,NULL,NULL,1),\
             ('fulfillment-2','order-2','F2','2026-01-15','ful-creator',1,NULL,NULL,1);\
             INSERT INTO employee_requests(id,company_id,kind,category,title,state,version,currency,requester_user_id,created_by,approval_json,purchase_order_id,created_at,updated_at) VALUES \
             ('request-1','company','purchase','equipment','Purchase one','awaiting_approval',1,'THB','requester-1','req-creator','{\"route\":{\"steps\":[{\"snapshot\":{\"spendingPolicy\":1}}]}}','order-1',1,1),\
             ('request-2','other-co','purchase','equipment','Purchase two','awaiting_approval',1,'THB','requester-2','req-creator','{}','order-2',1,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn flow_routing_request_reads() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            // The linked request resolves through its fulfillment.
            let fact = read_definitions_request(
                &mut transaction,
                "company",
                Some("fulfillment-1"),
            )
            .await
            .unwrap()
            .expect("linked request");
            assert_eq!(fact.requester_user_id, "requester-1");
            assert_eq!(fact.created_by, "req-creator");
            assert_eq!(
                fact.approval_json.as_deref(),
                Some("{\"route\":{\"steps\":[{\"snapshot\":{\"spendingPolicy\":1}}]}}")
            );

            // Foreign company, missing fulfillment and null source read
            // nothing (the retained first-row miss).
            assert!(
                read_definitions_request(&mut transaction, "other-co", Some("fulfillment-1"))
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                read_definitions_request(&mut transaction, "company", Some("missing"))
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                read_definitions_request(&mut transaction, "company", None)
                    .await
                    .unwrap()
                    .is_none()
            );

            // Company-wide snapshot read stays inside the company.
            let rows = read_workflow_requests(&mut transaction, "company")
                .await
                .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].source_id, "fulfillment-1");
            assert_eq!(rows[0].requester_user_id, "requester-1");
            assert!(read_workflow_requests(&mut transaction, "empty-co")
                .await
                .unwrap()
                .is_empty());
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
