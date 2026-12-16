//! Owner-local legacy-invoice fence and workflow journal/record reads.
//!
//! Exact Rust ports of the retained TypeScript reads the Workflow
//! invoice flow resolution awaits before/while resolving one invoice
//! (`adapters/flow-routing.ts` + `application/flow-routing.ts`):
//!
//! - `requireLegacyFinanceInvoiceFlow` (`adapters/document-purchases.ts`):
//!   an invoice whose `source_type` is `field_service` is refused with
//!   `NATIVE_SERVICE_INVOICE_FLOW_REQUIRED`; every other invoice —
//!   including a missing one, which the caller's document read then
//!   404s — passes. There is no purchase check and no access fact.
//! - `readDefinitionsJournal2` (`adapters/workflow-flow-routing-facts.ts`):
//!   the linked journal's `posted_by`, via the registered
//!   `finance_rd_workflow_journal_posted_by` plan.
//! - `readWorkflowJournals`: the company reference-journal rows
//!   (`finance_rd_workflow_reference_journal`, which already excludes
//!   native Field-owned journals), projected to `id`/`posted_by`.
//! - The workflow invoice document read
//!   (`finance_rd_workflow_document_invoice`), projected to the fields
//!   the retained invoice `definitions()` branch and the common
//!   current/blocker derivation consume. Columns the invoice table
//!   does not carry (`branch_id`, `department_id`, `workflow_stage`,
//!   `state`, `blocked_reason`, `cancelled_at`) read as empty, exactly
//!   like a missing key on the retained `Row`.
//!
//! All SQL is the crate's registered native read plans
//! (`native_finance_read_sql`), renumbered `?` -> `$n` in bind order;
//! no statement text is retyped here.
use crate::adapters::native_finance_read_sql::{
    FINANCE_RD_WORKFLOW_DOCUMENT_INVOICE, FINANCE_RD_WORKFLOW_JOURNAL_POSTED_BY,
    FINANCE_RD_WORKFLOW_REFERENCE_JOURNAL, RD_DOCUMENT_SOURCE_TYPE, read_statement,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// One reference-journal row (`readWorkflowJournals` projection).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkflowJournalRef {
    pub id: String,
    pub posted_by: Option<String>,
}

/// The workflow invoice document fields the retained invoice branch of
/// `definitions()` and the common current/blocker derivation read.
/// Text fields are empty when the column is absent or null, mirroring
/// the retained `Row`/`str()` access.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkflowInvoiceRecord {
    pub company_id: String,
    pub branch_id: String,
    pub department_id: String,
    pub kind: String,
    pub journal_id: String,
    pub source_type: String,
    pub source_id: String,
    pub created_by: String,
    pub approved_by: String,
    pub outstanding_minor: i64,
    pub workflow_stage: String,
    pub state: String,
    pub status: String,
    pub blocked_reason: String,
    pub cancelled_at: String,
    pub version: i64,
}

fn plan_sql(kind: &str) -> String {
    let statement = read_statement(kind).expect("invoice flow read statement must be registered");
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

fn int_of(row: &sqlx::postgres::PgRow, name: &str) -> i64 {
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(name) {
        return value;
    }
    text_of(row, name).parse().unwrap_or(0)
}

/// Retained `requireLegacyFinanceInvoiceFlow(database, actor, id)` read
/// half. `actor` is narrowed to the company the plan binds.
pub async fn require_invoice_flow_read(
    connection: &mut PgConnection,
    company_id: &str,
    id: &str,
) -> TxResult<()> {
    let source_type: Option<String> = sqlx::query_scalar::<_, Option<String>>(sqlx::AssertSqlSafe(
        plan_sql(RD_DOCUMENT_SOURCE_TYPE),
    ))
    .bind(id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await?
    .flatten();
    if source_type.as_deref() == Some("field_service") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "NATIVE_SERVICE_INVOICE_FLOW_REQUIRED",
            "Use the native Field invoice workflow.",
        )
        .into());
    }
    Ok(())
}

/// Retained `readDefinitionsJournal2(journal_id, company_id)`: the
/// linked journal's `posted_by`, or `None` when no journal row matches
/// (a null `posted_by` also reads as `None`).
pub async fn read_workflow_journal_posted_by(
    connection: &mut PgConnection,
    company_id: &str,
    journal_id: &str,
) -> TxResult<Option<String>> {
    Ok(
        sqlx::query_scalar::<_, Option<String>>(sqlx::AssertSqlSafe(plan_sql(
            FINANCE_RD_WORKFLOW_JOURNAL_POSTED_BY,
        )))
        .bind(journal_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?
        .flatten(),
    )
}

/// Retained `readWorkflowJournals(companyId)`: every non-native
/// reference journal in the company, newest first (the plan's order),
/// projected to `id`/`posted_by`.
pub async fn read_workflow_journals(
    connection: &mut PgConnection,
    company_id: &str,
) -> TxResult<Vec<WorkflowJournalRef>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(plan_sql(
        FINANCE_RD_WORKFLOW_REFERENCE_JOURNAL,
    )))
    .bind(company_id)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows
        .iter()
        .map(|row| WorkflowJournalRef {
            id: text_of(row, "id"),
            posted_by: row
                .try_get::<Option<String>, _>("posted_by")
                .ok()
                .flatten()
                .filter(|value| !value.is_empty())
                .or_else(|| {
                    let text = text_of(row, "posted_by");
                    (!text.is_empty()).then_some(text)
                }),
        })
        .collect())
}

/// Retained workflow invoice document read
/// (`finance_rd_workflow_document_invoice`): the company-scoped
/// invoice row projected to the invoice-branch fields, or `None`
/// when no invoice matches.
pub async fn read_workflow_invoice_record(
    connection: &mut PgConnection,
    company_id: &str,
    id: &str,
) -> TxResult<Option<WorkflowInvoiceRecord>> {
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(plan_sql(
        FINANCE_RD_WORKFLOW_DOCUMENT_INVOICE,
    )))
    .bind(id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await?
    else {
        return Ok(None);
    };
    Ok(Some(WorkflowInvoiceRecord {
        company_id: text_of(&row, "company_id"),
        branch_id: text_of(&row, "branch_id"),
        department_id: text_of(&row, "department_id"),
        kind: text_of(&row, "kind"),
        journal_id: text_of(&row, "journal_id"),
        source_type: text_of(&row, "source_type"),
        source_id: text_of(&row, "source_id"),
        created_by: text_of(&row, "created_by"),
        approved_by: text_of(&row, "approved_by"),
        outstanding_minor: int_of(&row, "outstanding_minor"),
        workflow_stage: text_of(&row, "workflow_stage"),
        state: text_of(&row, "state"),
        status: text_of(&row, "status"),
        blocked_reason: text_of(&row, "blocked_reason"),
        cancelled_at: text_of(&row, "cancelled_at"),
        version: int_of(&row, "version"),
    }))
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
            "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main chart','THB','system',0,0);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
             ('period-1','company','2026-01','2026-01-01','2026-01-31',1);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,parent_id,currency,created_at,updated_at) VALUES \
             ('acct-ar','chart-1','company','1100','Receivables','asset',NULL,'THB',0,0),\
             ('acct-rev','chart-1','company','4000','Revenue','revenue',NULL,'THB',0,0),\
             ('acct-cash','chart-1','company','1000','Cash','asset',NULL,'THB',0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party-1','company','customer','C-1','Customer One','THB',0,0);\
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,status,posted_by,created_by,created_at,updated_at) VALUES \
             ('journal-manual','company','chart-1','period-1','J1','2026-01-15','THB','manual','posted','poster-user','creator-user',1,1),\
             ('journal-field','company','chart-1','period-1','J2','2026-01-15','THB','field_service_parts','draft',NULL,'creator-user',1,1);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,source_type,source_id,status,journal_id,version,created_by,approved_by,created_at,updated_at) VALUES \
             ('invoice-sales','company','party-1','receivable','INV-1','2026-01-10','2026-02-10','THB',10000,10000,10000,'acct-ar','acct-rev','commerce_order','order-1','posted','journal-manual',3,'creator-user','approver-user',1,1),\
             ('invoice-field','company','party-1','receivable','INV-2','2026-01-10','2026-02-10','THB',20000,20000,20000,'acct-ar','acct-rev','field_service','order-9','draft',NULL,1,'creator-user',NULL,1,1),\
             ('invoice-payable','company','party-1','payable','INV-3','2026-01-10','2026-02-10','THB',5000,5000,0,'acct-rev','acct-cash',NULL,NULL,'posted',NULL,1,'creator-user',NULL,1,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn invoice_flow_guard_and_reads() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            // Sales and missing invoices pass (the document read 404s a
            // missing invoice downstream, like the retained path).
            require_invoice_flow_read(&mut transaction, "company", "invoice-sales")
                .await
                .unwrap();
            require_invoice_flow_read(&mut transaction, "company", "invoice-missing")
                .await
                .unwrap();
            require_invoice_flow_read(&mut transaction, "other-co", "invoice-field")
                .await
                .unwrap();

            // Native Field-owned invoices are refused loudly.
            let error = require_invoice_flow_read(&mut transaction, "company", "invoice-field")
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "NATIVE_SERVICE_INVOICE_FLOW_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Journal posted-by read (readDefinitionsJournal2).
            assert_eq!(
                read_workflow_journal_posted_by(&mut transaction, "company", "journal-manual")
                    .await
                    .unwrap(),
                Some("poster-user".to_owned())
            );
            assert_eq!(
                read_workflow_journal_posted_by(&mut transaction, "company", "journal-missing")
                    .await
                    .unwrap(),
                None
            );
            assert_eq!(
                read_workflow_journal_posted_by(&mut transaction, "other-co", "journal-manual")
                    .await
                    .unwrap(),
                None
            );

            // Reference journals exclude the native Field-owned journal.
            let journals = read_workflow_journals(&mut transaction, "company")
                .await
                .unwrap();
            assert_eq!(
                journals,
                vec![WorkflowJournalRef {
                    id: "journal-manual".to_owned(),
                    posted_by: Some("poster-user".to_owned()),
                }]
            );

            // Invoice record projection.
            let record = read_workflow_invoice_record(&mut transaction, "company", "invoice-sales")
                .await
                .unwrap()
                .expect("sales invoice");
            assert_eq!(record.kind, "receivable");
            assert_eq!(record.journal_id, "journal-manual");
            assert_eq!(record.source_type, "commerce_order");
            assert_eq!(record.source_id, "order-1");
            assert_eq!(record.created_by, "creator-user");
            assert_eq!(record.approved_by, "approver-user");
            assert_eq!(record.outstanding_minor, 10000);
            assert_eq!(record.status, "posted");
            assert_eq!(record.version, 3);
            assert_eq!(record.branch_id, "");
            let payable =
                read_workflow_invoice_record(&mut transaction, "company", "invoice-payable")
                    .await
                    .unwrap()
                    .expect("payable invoice");
            assert_eq!(payable.kind, "payable");
            assert_eq!(payable.outstanding_minor, 0);
            assert_eq!(payable.journal_id, "");
            assert!(
                read_workflow_invoice_record(&mut transaction, "company", "invoice-missing")
                    .await
                    .unwrap()
                    .is_none()
            );
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
