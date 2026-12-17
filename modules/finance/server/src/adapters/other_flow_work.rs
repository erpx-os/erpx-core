//! Finance invoice/journal rows for the Work Projection
//! `otherFlowWork` source.
//!
//! Owner-local Rust ports of the retained reads behind
//! `otherFlowWork(actor, reference)` for the invoice and journal
//! kinds (`workflow/application/flow-work.ts`):
//!
//! - invoice, non-reference: `workInvoiceRows` — finance-read
//!   authorization, then the registered work-rows plan
//!   (`FINANCE_RD_INVOICE_WORK_ROWS`, binds `[company_id]`,
//!   `updated_at DESC`, field-owned invoices excluded). A resolved
//!   purchase fact without history returns no rows, exactly like
//!   the retained adapter's `PACKAGE_REQUIRED` empty result.
//! - invoice, reference: `workflowReferenceRows` — the registered
//!   reference plan (`FINANCE_RD_WORKFLOW_REFERENCE_INVOICE`, binds
//!   `[company_id]`) with no permission/purchase gate at read time
//!   (the retained reference reader is ungated; per-row access is
//!   the caller's reference gate).
//! - journal, both modes: `workJournalRows` resolves through the
//!   same reference rows (`FINANCE_RD_WORKFLOW_REFERENCE_JOURNAL`,
//!   binds `[company_id]`, `created_at DESC`); the non-reference
//!   adapter's purchase-empty result applies when a resolved
//!   purchase fact has no history.
//!
//! Mapping onto the Work Projection payroll-shape row (kind is set
//! by the binding): `title` is the kind's retained title column
//! (`invoice_number` / `journal_number`), `updated_at` is the
//! kind's retained updated column (`updated_at` for invoices,
//! `created_at` for journals), `source_type` passes through
//! verbatim (the expense-claim invoice skip reads it),
//! `created_by` binds the retained own gate, and `archived_at` is
//! always `None` — neither finance table carries an archive column,
//! so the retained archived skip is inert for these kinds exactly
//! as in TypeScript. Statements execute verbatim from the
//! registered plans (`read_statement`), renumbered `?` -> `$n` in
//! bind order; no SQL is duplicated here.
use crate::adapters::native_finance_read_sql::read_statement;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Registered plan kind for non-reference invoice work rows.
pub const FINANCE_INVOICE_WORK_ROWS_KIND: &str = "finance_rd_invoice_work_rows";
/// Registered plan kind for reference invoice rows.
pub const FINANCE_WORKFLOW_REFERENCE_INVOICE_KIND: &str = "finance_rd_workflow_reference_invoice";
/// Registered plan kind for journal rows (both modes).
pub const FINANCE_WORKFLOW_REFERENCE_JOURNAL_KIND: &str = "finance_rd_workflow_reference_journal";

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_OTHER_FLOW_WORK_ACTOR_INVALID",
        "Use one bounded Finance other-flow work context.",
    )
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
}

/// Bounded Finance actor for the other-flow work reads: the
/// selected Company plus the current-applied `finance.read` fact
/// (the retained `authorize(actor, "finance.read")` outcome,
/// projected by composition).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinanceOtherFlowWorkActor {
    pub company_id: String,
    pub has_finance_read: bool,
}

/// Resolved purchase capability for the gated reads (retained
/// `history` axis): `None` means enforcement disabled / shadow, in
/// which case rows flow; `history: false` returns no rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceOtherFlowPurchaseAccess {
    pub history: bool,
    pub settle_existing: bool,
}

/// One row in the Work Projection `otherFlowWork` shape. `kind` is
/// set by the binding (`invoice` / `journal`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinanceOtherFlowWorkRow {
    pub id: String,
    pub title: String,
    pub updated_at: i64,
    pub archived_at: Option<String>,
    pub source_type: Option<String>,
    pub created_by: Option<String>,
}

/// Pure invoice mapping: title is `invoice_number`, updated is
/// `updated_at`, `source_type` passes through for the retained
/// expense-claim skip.
pub fn finance_invoice_other_flow_row(
    id: &str,
    invoice_number: &str,
    updated_at: i64,
    source_type: Option<&str>,
    created_by: &str,
) -> FinanceOtherFlowWorkRow {
    FinanceOtherFlowWorkRow {
        id: id.to_owned(),
        title: invoice_number.to_owned(),
        updated_at,
        archived_at: None,
        source_type: source_type.map(str::to_owned),
        created_by: Some(created_by.to_owned()),
    }
}

/// Pure journal mapping: title is `journal_number`, updated is
/// `created_at` (the retained journal updated column).
pub fn finance_journal_other_flow_row(
    id: &str,
    journal_number: &str,
    created_at: i64,
    source_type: &str,
    created_by: &str,
) -> FinanceOtherFlowWorkRow {
    FinanceOtherFlowWorkRow {
        id: id.to_owned(),
        title: journal_number.to_owned(),
        updated_at: created_at,
        archived_at: None,
        source_type: Some(source_type.to_owned()),
        created_by: Some(created_by.to_owned()),
    }
}

fn denied(
    actor: &FinanceOtherFlowWorkActor,
    access: Option<&FinanceOtherFlowPurchaseAccess>,
) -> bool {
    !actor.has_finance_read || access.is_some_and(|access| !access.history)
}

/// Renumber the registered plan's `?` placeholders to Postgres `$n`.
fn positional(sql: &str) -> String {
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

fn plan_sql(kind: &str) -> Result<String, Error> {
    read_statement(kind)
        .map(|statement| positional(statement.sql))
        .ok_or_else(|| PgTransactionError::Business(invalid_actor()))
}

async fn invoice_rows(
    connection: &mut PgConnection,
    actor: &FinanceOtherFlowWorkActor,
    kind: &str,
) -> Result<Vec<FinanceOtherFlowWorkRow>, Error> {
    if !valid_id(&actor.company_id) {
        return Err(invalid_actor().into());
    }
    let sql = plan_sql(kind)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&actor.company_id)
        .fetch_all(&mut *connection)
        .await?;
    rows.iter()
        .map(|row| {
            Ok(finance_invoice_other_flow_row(
                &row.try_get::<String, _>("id")?,
                &row.try_get::<String, _>("invoice_number")?,
                row.try_get::<i64, _>("updated_at")?,
                row.try_get::<Option<String>, _>("source_type")?.as_deref(),
                &row.try_get::<String, _>("created_by")?,
            ))
        })
        .collect()
}

/// Non-reference invoice rows: no `finance.read`, or a resolved
/// purchase fact without history, returns no rows without touching
/// the database — exactly the retained adapter gates.
pub async fn read_invoice_other_flow_work_rows_pg(
    connection: &mut PgConnection,
    actor: &FinanceOtherFlowWorkActor,
    access: Option<&FinanceOtherFlowPurchaseAccess>,
) -> Result<Vec<FinanceOtherFlowWorkRow>, Error> {
    if denied(actor, access) {
        return Ok(Vec::new());
    }
    invoice_rows(connection, actor, FINANCE_INVOICE_WORK_ROWS_KIND).await
}

/// Reference invoice rows: the registered reference plan verbatim,
/// with no permission/purchase gate at read time (retained
/// `workflowReferenceRows`); Company validity is still enforced.
pub async fn read_reference_invoice_other_flow_work_rows_pg(
    connection: &mut PgConnection,
    actor: &FinanceOtherFlowWorkActor,
) -> Result<Vec<FinanceOtherFlowWorkRow>, Error> {
    invoice_rows(connection, actor, FINANCE_WORKFLOW_REFERENCE_INVOICE_KIND).await
}

/// Journal rows for both modes (one registered reference plan):
/// a resolved purchase fact without history returns no rows,
/// mirroring the retained non-reference adapter empty result; the
/// reference binding passes `None` (ungated at read time).
pub async fn read_journal_other_flow_work_rows_pg(
    connection: &mut PgConnection,
    actor: &FinanceOtherFlowWorkActor,
    access: Option<&FinanceOtherFlowPurchaseAccess>,
) -> Result<Vec<FinanceOtherFlowWorkRow>, Error> {
    if access.is_some_and(|access| !access.history) {
        return Ok(Vec::new());
    }
    if !valid_id(&actor.company_id) {
        return Err(invalid_actor().into());
    }
    let sql = plan_sql(FINANCE_WORKFLOW_REFERENCE_JOURNAL_KIND)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&actor.company_id)
        .fetch_all(&mut *connection)
        .await?;
    rows.iter()
        .map(|row| {
            Ok(finance_journal_other_flow_row(
                &row.try_get::<String, _>("id")?,
                &row.try_get::<String, _>("journal_number")?,
                row.try_get::<i64, _>("created_at")?,
                &row.try_get::<String, _>("source_type")?,
                &row.try_get::<String, _>("created_by")?,
            ))
        })
        .collect()
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Acquire;

    fn actor() -> FinanceOtherFlowWorkActor {
        FinanceOtherFlowWorkActor {
            company_id: "company".into(),
            has_finance_read: true,
        }
    }

    #[test]
    fn mappings_carry_wp_fields_exactly() {
        let invoice = finance_invoice_other_flow_row(
            "inv-1",
            "INV-1",
            42,
            Some("expense_claim"),
            "creator-a",
        );
        assert_eq!(invoice.id, "inv-1");
        assert_eq!(invoice.title, "INV-1");
        assert_eq!(invoice.updated_at, 42);
        assert_eq!(invoice.archived_at, None);
        assert_eq!(invoice.source_type.as_deref(), Some("expense_claim"));
        assert_eq!(invoice.created_by.as_deref(), Some("creator-a"));

        let journal = finance_journal_other_flow_row("j-1", "JV-1", 9, "manual", "creator-b");
        assert_eq!(journal.title, "JV-1");
        assert_eq!(journal.updated_at, 9);
        assert_eq!(journal.archived_at, None);
        assert_eq!(journal.source_type.as_deref(), Some("manual"));
        assert_eq!(journal.created_by.as_deref(), Some("creator-b"));
    }

    #[test]
    fn plan_kinds_match_registered_plans() {
        for kind in [
            FINANCE_INVOICE_WORK_ROWS_KIND,
            FINANCE_WORKFLOW_REFERENCE_INVOICE_KIND,
            FINANCE_WORKFLOW_REFERENCE_JOURNAL_KIND,
        ] {
            let statement = read_statement(kind).unwrap();
            assert_eq!(statement.bind_count, 1, "{kind}");
            assert_eq!(statement.sql.matches('?').count(), 1, "{kind}");
        }
    }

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
             ('chart','company','Chart','THB','user',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES \
             ('debit','chart','company','1000','Debit','asset',0,0),\
             ('credit','chart','company','2000','Credit','liability',0,0);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
             ('period','company','2026-11','2026-11-01','2026-11-30',0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party','company','customer','CUST','Customer','THB',0,0),\
             ('foreign-party','foreign','customer','FCUST','Foreign','USD',0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,source_type,created_by,created_at,updated_at) VALUES \
             ('inv-expense','company','party','payable','INV-EXP','2026-11-01','2026-12-01','THB',100,100,100,'debit','credit','expense_claim','creator-a',1,5),\
             ('inv-sales','company','party','receivable','INV-1','2026-11-02','2026-12-02','THB',200,200,200,'debit','credit',NULL,'creator-b',2,9),\
             ('inv-foreign','foreign','foreign-party','receivable','INV-F','2026-11-03','2026-12-03','USD',300,300,300,'debit','credit',NULL,'creator-c',3,99);\
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,created_by,created_at,updated_at) VALUES \
             ('jrn-1','company','chart','period','JV-1','2026-11-01','THB','manual','creator-a',4,8),\
             ('jrn-foreign','foreign','chart','period','JV-F','2026-11-02','USD','manual','creator-b',5,99);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    use super::fixture;

    #[tokio::test]
    async fn other_flow_rows_map_scope_and_gates_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let actor = actor();

            // Non-reference invoice rows: owner order (updated_at DESC),
            // expense-claim source_type carried for the WP skip.
            let rows = read_invoice_other_flow_work_rows_pg(&mut transaction, &actor, None)
                .await
                .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(ids, ["inv-sales", "inv-expense"]);
            assert_eq!(rows[0].title, "INV-1");
            assert_eq!(rows[0].updated_at, 9);
            assert_eq!(rows[0].archived_at, None);
            assert_eq!(rows[1].source_type.as_deref(), Some("expense_claim"));
            assert_eq!(rows[1].created_by.as_deref(), Some("creator-a"));

            // No finance.read: denied to empty without a read.
            let denied_actor = FinanceOtherFlowWorkActor {
                has_finance_read: false,
                ..actor.clone()
            };
            assert!(
                read_invoice_other_flow_work_rows_pg(&mut transaction, &denied_actor, None,)
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Purchase history=false: denied to empty.
            let no_history = FinanceOtherFlowPurchaseAccess {
                history: false,
                settle_existing: false,
            };
            assert!(
                read_invoice_other_flow_work_rows_pg(&mut transaction, &actor, Some(&no_history),)
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Reference invoice rows: same company scope, ungated.
            let reference =
                read_reference_invoice_other_flow_work_rows_pg(&mut transaction, &actor)
                    .await
                    .unwrap();
            assert_eq!(reference.len(), 2);
            let foreign_actor = FinanceOtherFlowWorkActor {
                company_id: "foreign".into(),
                has_finance_read: false,
            };
            let foreign_rows =
                read_reference_invoice_other_flow_work_rows_pg(&mut transaction, &foreign_actor)
                    .await
                    .unwrap();
            assert_eq!(
                foreign_rows
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["inv-foreign"]
            );

            // Journal rows: title/updated from journal_number/created_at.
            let journals = read_journal_other_flow_work_rows_pg(&mut transaction, &actor, None)
                .await
                .unwrap();
            assert_eq!(journals.len(), 1);
            assert_eq!(journals[0].title, "JV-1");
            assert_eq!(journals[0].updated_at, 4);
            assert_eq!(journals[0].source_type.as_deref(), Some("manual"));
            assert!(
                read_journal_other_flow_work_rows_pg(&mut transaction, &actor, Some(&no_history),)
                    .await
                    .unwrap()
                    .is_empty()
            );
        })
        .await;
    }
}
