//! PostgreSQL adapter for the Field financial work-rows read.
//!
//! Enumerates the Field-owned financial candidates on the caller's own
//! connection by executing this crate's registered Field finance-lineage
//! plans (`field_finance_source("invoice")` / `("partsJournal")`, the
//! same fixed statements Finance consumers already read through this
//! owner) under an outer company predicate, kind tag and the retained
//! 10,000-row bound. No plan text is retyped here: the lineage joins
//! (billing release -> receipt -> invoice / consumption -> journal ->
//! money snapshot, balanced journal lines) stay in the one registered
//! contract. The caller owns the Holding transaction; this adapter never
//! opens, locks or commits one and reads no other owner's tables beyond
//! the registered plans' own joins.
use super::finance_lineage::{field_finance_source, field_finance_source_read_locks};
use crate::finance::domain::field_financial_work::{
    FIELD_FINANCIAL_WORK_LIMIT, FieldFinancialKind, FieldFinancialPurchaseAccess,
    FieldFinancialWorkActor, FieldFinancialWorkRow, field_financial_denied,
    validate_field_financial_actor,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

fn limit_error() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FIELD_FINANCIAL_WORK_LIMIT",
        "The Field financial Work contribution exceeds its bounded read.",
    )
    .into()
}

fn row_error() -> Error {
    BusinessError::invalid(
        "FIELD_FINANCIAL_WORK_ROW_INVALID",
        "The Field financial candidate row is malformed.",
    )
    .into()
}

/// Acquire the registered Field finance source fences (the same fixed
/// lock statements the Finance lineage consumers acquire) before the
/// caller's first snapshot. A conflict must retry the whole unit; these
/// locks are not a source or access grant.
pub async fn lock_field_financial_work_sources(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FIELD_FINANCIAL_WORK_TRANSACTION_REQUIRED").into());
    }
    for statement in field_finance_source_read_locks() {
        sqlx::query(sqlx::AssertSqlSafe(statement.as_str()))
            .execute(&mut *c)
            .await?;
    }
    Ok(())
}

/// Read the typed Field financial work rows for one actor on the caller's
/// connection.
///
/// Binding contract for Work Projection (`fieldFinancialWork`): resolve
/// `access` on this same connection before calling — `None` only when
/// package enforcement is disabled, otherwise `history` (any of
/// `finance.accounting` / `finance.service-invoice` history under the
/// retained current-assignment revalidation) and `can_post_invoice` (the
/// retained settle-existing axis the binding passes into its per-row Flow
/// reads). A denied actor (no `finance.read`, no `module.finance.read`,
/// or no history axis) returns an empty vec without touching the
/// database, never an error. Rows are company-scoped by the outer
/// predicate on the registered plans; branch/department scope is not in
/// the plans and stays with the binding's per-row owner reads. Job
/// construction (the retained source is not beta-skipped; the production
/// `finance` module gate) is decided by the caller before invoking
/// this port.
pub async fn read_field_financial_work_rows(
    connection: &mut PgConnection,
    actor: &FieldFinancialWorkActor,
    access: Option<&FieldFinancialPurchaseAccess>,
) -> Result<Vec<FieldFinancialWorkRow>, Error> {
    if field_financial_denied(actor, access) {
        return Ok(Vec::new());
    }
    validate_field_financial_actor(actor).map_err(Error::from)?;
    let sql = format!(
        "SELECT kind,id,billing_release_id FROM (SELECT 'invoice'::text kind,s.id,s.money_source_id billing_release_id FROM ({}) s WHERE s.company_id=$1 UNION ALL SELECT 'journal'::text,s.id,NULL::text FROM ({}) s WHERE s.company_id=$1) candidates ORDER BY kind,id LIMIT {}",
        field_finance_source("invoice"),
        field_finance_source("partsJournal"),
        FIELD_FINANCIAL_WORK_LIMIT + 1,
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(&actor.company_id)
        .fetch_all(&mut *connection)
        .await?;
    if rows.len() > FIELD_FINANCIAL_WORK_LIMIT {
        return Err(limit_error());
    }
    let mut work = Vec::with_capacity(rows.len());
    for row in rows {
        let kind: String = row.try_get("kind").map_err(|_| row_error())?;
        let kind = FieldFinancialKind::parse(&kind).ok_or_else(row_error)?;
        work.push(FieldFinancialWorkRow {
            kind,
            id: row.try_get("id").map_err(|_| row_error())?,
            billing_release_id: row
                .try_get::<Option<String>, _>("billing_release_id")
                .map_err(|_| row_error())?,
        });
    }
    Ok(work)
}

#[cfg(test)]
#[path = "../../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finance::domain::field_financial_work::field_financial_work_item;
    use serde_json::{Value, json};

    fn actor() -> FieldFinancialWorkActor {
        FieldFinancialWorkActor {
            user_id: "releaser-a".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            has_finance_read: true,
            has_module_finance_read: true,
        }
    }

    async fn setup(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
        // Minimal column sets for the registered invoice/partsJournal
        // plans; only the joined predicates matter here.
        sqlx::raw_sql(
            "CREATE TABLE field_service_agreements(id text,company_id text,branch_id text,department_id text,customer_id text);\
             CREATE TABLE field_service_orders(id text,agreement_id text,version bigint,company_id text,branch_id text,department_id text);\
             CREATE TABLE field_service_billing_releases(id text,order_id text,agreement_id text,customer_id text,currency text,amount_minor bigint,source_order_version bigint,status text,released_by text,pricing_date text);\
             CREATE TABLE field_service_order_events(id text,order_id text,version bigint,action text,status text,actor_id text,details_json jsonb);\
             CREATE TABLE field_service_part_reservations(id text,order_id text,warehouse_id text,product_id text);\
             CREATE TABLE command_receipts(command_id text,operation text,record_id text,actor_id text,authority_json text);\
             CREATE TABLE finance_invoices(id text,company_id text,kind text,source_type text,source_id text,party_id text,currency text,total_minor bigint,invoice_date text,journal_id text);\
             CREATE TABLE finance_journals(id text,company_id text,source_type text,source_id text,currency text);\
             CREATE TABLE finance_journal_lines(journal_id text,debit_minor bigint,credit_minor bigint);\
             CREATE TABLE operational_inventory_consumptions(id text,source_id text,company_id text,branch_id text,department_id text,source_version bigint,journal_id text,warehouse_id text,product_id text,source_kind text,quantity_milli bigint,value_minor bigint,currency text,created_by text);\
             CREATE TABLE money_transaction_snapshots(company_id text,source_type text,source_id text,amount_kind text,currency text,amount_units bigint);\
             INSERT INTO field_service_agreements VALUES ('agreement-1','company','branch-1','dept-1','customer-1'),('agreement-2','foreign','branch-9',NULL,'customer-9');\
             INSERT INTO field_service_orders VALUES ('order-1','agreement-1',5,'company','branch-1','dept-1'),('order-2','agreement-2',5,'foreign','branch-9',NULL);\
             INSERT INTO field_service_billing_releases VALUES \
             ('field-billing-cmd-1','order-1','agreement-1','customer-1','THB',12500,4,'released','releaser-a','2026-11-04'),\
             ('field-billing-cmd-2','order-2','agreement-2','customer-9','THB',900,4,'released','releaser-b','2026-11-04');\
             INSERT INTO field_service_order_events(id,order_id,version,action,status,actor_id,details_json) VALUES \
             ('service-order-event-cmd-1','order-1',4,'release-billing','billed','releaser-a','{}'),\
             ('service-order-event-cmd-2','order-2',4,'release-billing','billed','releaser-b','{}'),\
             ('service-order-event-cmd-3','order-1',3,'issue-part','issued','tech-a','{\"consumptionId\":\"operational-part-cmd-3\",\"journalId\":\"journal-1\",\"reservationId\":\"reservation-1\",\"quantityMilli\":\"2000\",\"costMinor\":\"500\"}');\
             INSERT INTO field_service_part_reservations VALUES ('reservation-1','order-1','warehouse-1','product-1');\
             INSERT INTO command_receipts VALUES \
             ('cmd-1','field.order.release-billing','order-1','releaser-a','{\"companyId\":\"company\"}'),\
             ('cmd-2','field.order.release-billing','order-2','releaser-b','{\"companyId\":\"foreign\"}'),\
             ('cmd-3','field.order.issue-part','order-1','tech-a','{\"companyId\":\"company\"}');\
             INSERT INTO finance_invoices(id,company_id,kind,source_type,source_id,party_id,currency,total_minor,invoice_date,journal_id) VALUES \
             ('field-invoice-cmd-1','company','receivable','field_service','order-1','customer-1','THB',12500,'2026-11-04',NULL),\
             ('field-invoice-cmd-2','foreign','receivable','field_service','order-2','customer-9','THB',900,'2026-11-04',NULL);\
             INSERT INTO operational_inventory_consumptions VALUES ('operational-part-cmd-3','order-1','company','branch-1','dept-1',3,'journal-1','warehouse-1','product-1','field_service',2000,500,'THB','tech-a');\
             INSERT INTO finance_journals VALUES ('journal-1','company','field_service_parts','operational-part-cmd-3','THB');\
             INSERT INTO finance_journal_lines VALUES ('journal-1',500,0),('journal-1',0,500);\
             INSERT INTO money_transaction_snapshots VALUES \
             ('company','field_service_billing_release','field-billing-cmd-1','invoice_total','THB',12500),\
             ('foreign','field_service_billing_release','field-billing-cmd-2','invoice_total','THB',900),\
             ('company','operational_inventory_consumption','operational-part-cmd-3','stock_cost','THB',500)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn financial_work_rows_allow_scope_deny_and_presentation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let holding = actor();
            let access = FieldFinancialPurchaseAccess {
                history: true,
                can_post_invoice: true,
            };

            // Registered plans under the company predicate, ordered by
            // kind then id: the company invoice + journal candidates,
            // never the foreign company's invoice.
            let rows = read_field_financial_work_rows(&mut transaction, &holding, Some(&access))
                .await
                .unwrap();
            let found: Vec<(String, String, Option<String>)> = rows
                .iter()
                .map(|row| {
                    (
                        row.kind.as_str().into(),
                        row.id.clone(),
                        row.billing_release_id.clone(),
                    )
                })
                .collect();
            assert_eq!(
                found,
                [
                    (
                        "invoice".into(),
                        "field-invoice-cmd-1".into(),
                        Some("field-billing-cmd-1".into())
                    ),
                    ("journal".into(), "journal-1".into(), None),
                ]
            );

            // Company isolation.
            let mut foreign = holding.clone();
            foreign.company_id = "foreign".into();
            let foreign_rows =
                read_field_financial_work_rows(&mut transaction, &foreign, Some(&access))
                    .await
                    .unwrap();
            assert_eq!(foreign_rows.len(), 1);
            assert_eq!(foreign_rows[0].id, "field-invoice-cmd-2");

            // Deny-to-empty owner gates: no rows and no error.
            let mut unreadable = holding.clone();
            unreadable.has_finance_read = false;
            assert!(
                read_field_financial_work_rows(&mut transaction, &unreadable, Some(&access))
                    .await
                    .unwrap()
                    .is_empty()
            );
            let mut unmoduled = holding.clone();
            unmoduled.has_module_finance_read = false;
            assert!(
                read_field_financial_work_rows(&mut transaction, &unmoduled, None)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let historyless = FieldFinancialPurchaseAccess {
                history: false,
                can_post_invoice: false,
            };
            assert!(
                read_field_financial_work_rows(&mut transaction, &holding, Some(&historyless))
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Presentation over the invoice row with a binding-supplied
            // record + flow (creator sees the todo row).
            let invoice = rows
                .iter()
                .find(|row| row.kind == FieldFinancialKind::Invoice)
                .unwrap();
            let record = json!({
                "id": "field-invoice-cmd-1",
                "version": 2,
                "status": "draft",
                "invoice_number": "INV-1",
                "updated_at": 9,
                "created_by": "releaser-a",
            });
            let flow = json!({
                "kind": "invoice",
                "recordId": "field-invoice-cmd-1",
                "recordVersion": 2,
                "state": "draft",
                "canAct": true,
                "canManage": false,
                "blocker": Value::Null,
                "steps": [],
                "current": {"action":"Post invoice","teamName":"Finance","primary":Value::Null},
                "next": Value::Null,
                "history": [],
            });
            let item = field_financial_work_item(invoice, &holding, &record, &flow)
                .unwrap()
                .unwrap();
            assert_eq!(item.title, "INV-1");
            assert_eq!(item.href, "/finance/invoices/field-invoice-cmd-1");
            assert_eq!(item.queue, "todo");
            assert_eq!(item.relationships, ["requested", "assigned"]);
            assert_eq!(item.responsible_queue, "Finance");

            // A malformed company fails closed instead of reaching SQL.
            let mut malformed = holding.clone();
            malformed.company_id = "bad company".into();
            match read_field_financial_work_rows(&mut transaction, &malformed, None)
                .await
                .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                    assert_eq!(error.code, "FIELD_FINANCIAL_WORK_ACTOR_INVALID");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
