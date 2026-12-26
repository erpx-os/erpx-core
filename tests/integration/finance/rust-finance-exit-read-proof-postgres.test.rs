use erpx_finance_server::public::{
    FinanceActor,
    accounting_profiles_list::read_accounting_profiles_list,
    downstream_reads::ReadFacts,
    finance_invoice_read::{InvoicePage, InvoicePageQuery, read_invoice_aging, read_invoice_page},
    journal_detail::{FinanceJournalDetail, FinanceLedgerValue, read_journal_detail},
    journal_list::{JournalList, read_journal_list},
    journal_workspace::{FinanceJournalRecordWorkspace, read_journal_record_workspace},
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected an owner business failure, got {other:?}"),
    }
}

fn denied(error: PgTransactionError<BusinessError>, kind: FailureKind, code: &str) {
    let error = business(error);
    assert_eq!(error.kind, kind);
    assert_eq!(error.code, code);
}

fn actor(company: &str) -> FinanceActor {
    FinanceActor {
        user_id: UserId::new("fixture-b").unwrap(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new(company).unwrap(),
        assignment_id: AssignmentId::new("finance-fixture-b").unwrap(),
    }
}

fn granted() -> ReadFacts {
    ReadFacts {
        has_permission: true,
        purchased: true,
        enforcement_disabled: false,
    }
}

async fn migrate(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn setup(pool: &DatabasePool) {
    migrate(pool).await;
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active',1);\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
         ('chart','company','Primary','THB','fixture-a',0,0),\
         ('book-chart','company','Secondary','THB','fixture-a',0,0),\
         ('chart-f','foreign','Foreign primary','THB','fixture-a',0,0);\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
         ('period','company','January','2026-01-01','2026-01-31',0),\
         ('period-f','foreign','January foreign','2026-01-01','2026-01-31',0);\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at) VALUES \
         ('cash','company','chart','100','Cash','asset','THB',1,'bank','active',1,0,0),\
         ('sales','company','chart','400','Sales','revenue','THB',0,'none','active',1,0,0),\
         ('ar','company','chart','1100','Trade receivables','asset','THB',1,'receivable','active',1,0,0),\
         ('book-cash','company','book-chart','100','Book cash','asset','THB',1,'bank','active',1,0,0),\
         ('book-sales','company','book-chart','400','Book sales','revenue','THB',0,'none','active',1,0,0),\
         ('cash-f','foreign','chart-f','100','Foreign cash','asset','THB',1,'bank','active',1,0,0),\
         ('sales-f','foreign','chart-f','400','Foreign sales','revenue','THB',0,'none','active',1,0,0),\
         ('ar-f','foreign','chart-f','1100','Foreign receivables','asset','THB',1,'receivable','active',1,0,0);\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at) VALUES \
         ('party-1','company','customer','CUST-1','Exit customer','THB','active',1,0,0),\
         ('party-f','foreign','customer','CUST-F','Foreign customer','THB','active',1,0,0);\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,source_id,memo,status,version,is_opening,created_by,posted_by,posted_at,created_at,updated_at) VALUES \
         ('journal-exitdetail','company','chart','period','J-exitdetail','2026-01-15','THB','manual',NULL,'Exit journal','draft',1,0,'fixture-a',NULL,NULL,0,0),\
         ('journal-book1','company','book-chart','period','J-BOOK1','2026-01-15','THB','manual',NULL,'Secondary journal','draft',1,0,'fixture-a',NULL,NULL,0,0),\
         ('journal-aging','company','chart','period','J-AGING','2026-10-01','THB','manual',NULL,'Aging journal','posted',2,0,'fixture-a','fixture-b',0,0,0),\
         ('journal-f','foreign','chart-f','period-f','J-FOREIGN','2026-01-15','THB','manual',NULL,'Foreign journal','draft',1,0,'fixture-a',NULL,NULL,0,0);\
         INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES \
         ('line-exit1-debit','journal-exitdetail','cash',10000,0,10000,0,0),\
         ('line-exit1-credit','journal-exitdetail','sales',0,10000,0,10000,1),\
         ('line-book1-debit','journal-book1','book-cash',5000,0,5000,0,0),\
         ('line-book1-credit','journal-book1','book-sales',0,5000,0,5000,1);\
         INSERT INTO finance_book_rules(id,company_id,primary_chart_id,secondary_chart_id,effective_date,status,version,prepared_by,reviewed_by,reason,opening_json,opening_hash,opening_period_id,created_at,reviewed_at) VALUES \
         ('rule-1','company','chart','book-chart','2026-01-01','draft',1,'fixture-a','fixture-b','Exit secondary book','[]','synthetic-opening-hash','period',0,0);\
         INSERT INTO finance_book_postings(primary_journal_id,secondary_journal_id,rule_id,company_id,source_version,created_at) VALUES \
         ('journal-exitdetail','journal-book1','rule-1','company',1,0);\
         INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,status,version,created_by,created_at,updated_at,base_total_minor,base_outstanding_minor,journal_id,fx_rate_micros) VALUES \
         ('inv-1','company','party-1','receivable','INV-EXIT-1','2026-10-01','2026-11-10','THB',10000,0,10000,10000,'ar','sales','posted',1,'fixture-a',0,0,10000,10000,'journal-aging',1000000),\
         ('inv-2','company','party-1','payable','BILL-EXIT-1','2026-09-15','2026-09-20','THB',15000,0,15000,15000,'sales','ar','posted',1,'fixture-a',0,0,15000,15000,NULL,1000000),\
         ('inv-f','foreign','party-f','receivable','INV-FOREIGN','2026-10-01','2026-11-10','THB',7000,0,7000,7000,'ar-f','sales-f','posted',1,'fixture-a',0,0,7000,7000,NULL,1000000);\
         INSERT INTO finance_accounting_profiles(id,company_id,statutory_chart_id,standard,fiscal_start_month,effective_date,eligibility_evidence,policy_evidence,tax_basis,inventory_policy,depreciation_policy,status,version,prepared_by,reviewed_by,review_reason,created_at,reviewed_at) VALUES \
         ('profile-1','company','chart','TFRS for NPAEs',1,'2020-01-01','Reviewed eligibility','Reviewed policies','current_tax','moving_average','straight_line','approved',1,'fixture-a','fixture-b','Independent review',0,0),\
         ('profile-f','foreign','chart-f','TFRS for NPAEs',1,'2020-01-01','Reviewed eligibility','Reviewed policies','current_tax','moving_average','straight_line','approved',1,'fixture-a','fixture-b','Independent review',0,0);\
         INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at) VALUES \
         ('exitdetail','finance.journal.create','fixture-a',repeat('a',64),'journal-exitdetail','{\"id\":\"journal-exitdetail\",\"number\":\"J-exitdetail\",\"status\":\"draft\",\"version\":1}','{\"companyId\":\"company\"}',0);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    for index in 0..31 {
        let id = format!("inv-page-{index:02}");
        let number = format!("INV-PAGE-{index:02}");
        sqlx::query(
            "INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,status,version,created_by,created_at,updated_at,base_total_minor,base_outstanding_minor,journal_id,fx_rate_micros) VALUES ($1,'company','party-1','receivable',$2,'2026-10-02','2026-12-31','THB',100,0,100,100,'ar','sales','posted',1,'fixture-a',$3,$3,100,100,'journal-aging',1000000)",
        )
        .bind(&id)
        .bind(&number)
        .bind(1_000 + index)
        .execute(pool.raw())
        .await
        .unwrap();
    }
}

async fn invoice_page(
    pool: &DatabasePool,
    company: &str,
    query: InvoicePageQuery,
) -> Result<InvoicePage, PgTransactionError<BusinessError>> {
    let company = company.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let company = company.clone();
            let query = query.clone();
            Box::pin(async move { read_invoice_page(connection, &company, &query).await })
        })
        .await
}

async fn invoice_aging(
    pool: &DatabasePool,
    company: &str,
    kind: &str,
    as_of: &str,
    chart_id: Option<&str>,
) -> Result<Vec<serde_json::Value>, PgTransactionError<BusinessError>> {
    let company = company.to_owned();
    let kind = kind.to_owned();
    let as_of = as_of.to_owned();
    let chart_id = chart_id.map(str::to_owned);
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let company = company.clone();
            let kind = kind.clone();
            let as_of = as_of.clone();
            let chart_id = chart_id.clone();
            Box::pin(async move {
                read_invoice_aging(connection, &company, &kind, &as_of, chart_id.as_deref()).await
            })
        })
        .await
}

async fn journal_list(
    pool: &DatabasePool,
    company: &str,
    chart_id: Option<&str>,
    status: &str,
    cursor: Option<&str>,
) -> Result<JournalList, PgTransactionError<BusinessError>> {
    let company = company.to_owned();
    let chart_id = chart_id.map(str::to_owned);
    let status = status.to_owned();
    let cursor = cursor.map(str::to_owned);
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let company = company.clone();
            let chart_id = chart_id.clone();
            let status = status.clone();
            let cursor = cursor.clone();
            Box::pin(async move {
                read_journal_list(
                    connection,
                    &company,
                    chart_id.as_deref(),
                    &status,
                    cursor.as_deref(),
                )
                .await
            })
        })
        .await
}

async fn journal_detail(
    pool: &DatabasePool,
    actor: FinanceActor,
    id: &str,
) -> Result<FinanceJournalDetail, PgTransactionError<BusinessError>> {
    let id = id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let id = id.clone();
            Box::pin(async move {
                let record = RecordId::new(id).unwrap();
                read_journal_detail(connection, &actor, &record)
                    .await
                    .map(|current| current.detail().clone())
            })
        })
        .await
}

async fn journal_workspace(
    pool: &DatabasePool,
    actor: FinanceActor,
    id: &str,
) -> Result<FinanceJournalRecordWorkspace, PgTransactionError<BusinessError>> {
    let id = id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let id = id.clone();
            Box::pin(async move {
                let record = RecordId::new(id).unwrap();
                read_journal_record_workspace(connection, &actor, &record)
                    .await
                    .map(|current| current.data().clone())
            })
        })
        .await
}

async fn profiles(
    pool: &DatabasePool,
    company: &str,
    facts: ReadFacts,
) -> Result<Vec<serde_json::Value>, PgTransactionError<BusinessError>> {
    let company = company.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let company = company.clone();
            Box::pin(
                async move { read_accounting_profiles_list(connection, &company, &facts).await },
            )
        })
        .await
}

fn query(
    kind: &str,
    status: &str,
    queue: &str,
    q: &str,
    chart: Option<&str>,
    cursor: Option<String>,
) -> InvoicePageQuery {
    InvoicePageQuery {
        q: q.into(),
        kind: kind.into(),
        status: status.into(),
        queue: queue.into(),
        chart_id: chart.map(Into::into),
        cursor,
    }
}

async fn walk_invoices(
    pool: &DatabasePool,
    company: &str,
    target: &str,
) -> (Option<serde_json::Value>, usize, usize) {
    let mut seen: Vec<String> = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0usize;
    let mut walked = 0usize;
    loop {
        let page = invoice_page(pool, company, query("", "", "", "", None, cursor.clone()))
            .await
            .unwrap();
        pages += 1;
        walked += page.items.len();
        if let Some(found) = page
            .items
            .iter()
            .find(|row| row.get("id").and_then(serde_json::Value::as_str) == Some(target))
        {
            return (Some(found.clone()), pages, walked);
        }
        let Some(next) = page.next_cursor else {
            return (None, pages, walked);
        };
        assert!(!seen.contains(&next), "invoice pagination loop");
        seen.push(next.clone());
        cursor = Some(next);
    }
}

fn with_database<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    sqlx::test_block_on(async move {
        let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
            .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert!(
            matches!(admin_options.get_port(), 5432 | 49152),
            "only the shared or ERPX macOS development PostgreSQL port is authorized"
        );
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let mut admin = PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        static NEXT_DATABASE: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "{}{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_DATABASE.fetch_add(1, Ordering::SeqCst)
        );
        let name = format!("erpx_dev_rust_finexit_{token}");
        let lease = format!("erpx-rust-fin-exit-test:{token}");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        let pool = connect_pool(
            &config,
            PoolLimits {
                max_connections: 2,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        test(pool.clone()).await;
        pool.close().await;
        let ownership = sqlx::query(
            "SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1",
        )
        .bind(&name)
        .fetch_one(&mut admin)
        .await
        .unwrap();
        assert_eq!(ownership.get::<String, _>("owner"), "erpx_test_admin");
        assert_eq!(ownership.get::<String, _>("lease"), lease);
        for attempt in 0..30 {
            match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                .execute(&mut admin)
                .await
            {
                Ok(_) => break,
                Err(error)
                    if error.as_database_error().and_then(|e| e.code()).as_deref()
                        == Some("55006")
                        && attempt < 29 =>
                {
                    std::thread::sleep(Duration::from_millis(100))
                }
                Err(error) => panic!(
                    "owned test database cleanup failed (SQLSTATE {:?})",
                    error.as_database_error().and_then(|e| e.code())
                ),
            }
        }
    });
}

#[test]
fn invoice_page_aging_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let first = invoice_page(&pool, "company", query("", "", "", "", None, None))
                .await
                .unwrap();
            assert_eq!(first.items.len(), 30);
            assert!(first.has_more);
            assert!(first.next_cursor.is_some());
            assert_eq!(first.items[0]["party_name"], "Exit customer");
            assert!(first.items.iter().all(|row| {
                row.get("party_name")
                    .and_then(serde_json::Value::as_str)
                    .is_some()
            }));
            let second = invoice_page(&pool, "company", query("", "", "", "", None, None))
                .await
                .unwrap();
            assert_eq!(
                serde_json::to_value(&first).unwrap(),
                serde_json::to_value(&second).unwrap()
            );
            let (found, pages, _) = walk_invoices(&pool, "company", "inv-page-00").await;
            assert_eq!(found.unwrap()["invoice_number"], "INV-PAGE-00");
            assert_eq!(pages, 2);
            let (missing, pages, walked) = walk_invoices(&pool, "company", "inv-missing").await;
            assert!(missing.is_none());
            assert_eq!(pages, 2);
            assert_eq!(walked, 33);
            let foreign = invoice_page(&pool, "foreign", query("", "", "", "", None, None))
                .await
                .unwrap();
            assert_eq!(foreign.items.len(), 1);
            assert_eq!(foreign.items[0]["id"], "inv-f");
            let ghost = invoice_page(&pool, "ghost", query("", "", "", "", None, None))
                .await
                .unwrap();
            assert!(ghost.items.is_empty());
            assert!(!ghost.has_more);
            assert!(ghost.next_cursor.is_none());
            let foreign_chart = invoice_page(
                &pool,
                "company",
                query("", "", "", "", Some("chart-f"), None),
            )
            .await
            .unwrap();
            assert!(foreign_chart.items.is_empty());
            assert!(!foreign_chart.has_more);
            assert!(foreign_chart.next_cursor.is_none());
            let searched = invoice_page(
                &pool,
                "company",
                query("", "", "", "NO-SUCH-INVOICE", None, None),
            )
            .await
            .unwrap();
            assert!(searched.items.is_empty());
            assert!(searched.next_cursor.is_none());
            denied(
                invoice_page(&pool, "", query("", "", "", "", None, None))
                    .await
                    .unwrap_err(),
                FailureKind::Unavailable,
                "FINANCE_INVOICE_READ_UNAVAILABLE",
            );
            denied(
                invoice_page(&pool, "company", query("bogus", "", "", "", None, None))
                    .await
                    .unwrap_err(),
                FailureKind::InvalidInput,
                "FINANCE_INVOICE_QUERY_INVALID",
            );
            denied(
                invoice_page(
                    &pool,
                    "company",
                    query("", "", "", "DIFFERENT", None, first.next_cursor.clone()),
                )
                .await
                .unwrap_err(),
                FailureKind::InvalidInput,
                "INVALID_CURSOR",
            );
            let aging = invoice_aging(&pool, "company", "receivable", "2026-11-04", Some("chart"))
                .await
                .unwrap();
            let inv1 = aging
                .iter()
                .find(|row| row.get("id").and_then(serde_json::Value::as_str) == Some("inv-1"))
                .unwrap();
            assert_eq!(inv1["bucket"], "current");
            assert_eq!(inv1["outstanding_minor"], 10_000);
            assert!(
                aging
                    .iter()
                    .all(|row| row.get("id").and_then(serde_json::Value::as_str) != Some("inv-f"))
            );
            let aging_second =
                invoice_aging(&pool, "company", "receivable", "2026-11-04", Some("chart"))
                    .await
                    .unwrap();
            assert_eq!(aging, aging_second);
            let payable_aging =
                invoice_aging(&pool, "company", "payable", "2026-11-04", Some("chart"))
                    .await
                    .unwrap();
            assert_eq!(payable_aging.len(), 1);
            assert_eq!(payable_aging[0]["id"], "inv-2");
            assert_eq!(payable_aging[0]["bucket"], "31-60");
            assert_eq!(payable_aging[0]["outstanding_minor"], 15_000);
            let foreign_aging = invoice_aging(
                &pool,
                "foreign",
                "receivable",
                "2026-11-04",
                Some("chart-f"),
            )
            .await
            .unwrap();
            assert_eq!(foreign_aging.len(), 1);
            assert_eq!(foreign_aging[0]["id"], "inv-f");
            let ghost_aging = invoice_aging(&pool, "ghost", "receivable", "2026-11-04", None)
                .await
                .unwrap();
            assert!(ghost_aging.is_empty());
            denied(
                invoice_aging(&pool, "company", "receivable", "2026-02-30", None)
                    .await
                    .unwrap_err(),
                FailureKind::InvalidInput,
                "FINANCE_INVOICE_AGING_QUERY_INVALID",
            );
            denied(
                invoice_aging(&pool, "", "receivable", "2026-11-04", None)
                    .await
                    .unwrap_err(),
                FailureKind::InvalidInput,
                "FINANCE_INVOICE_AGING_QUERY_INVALID",
            );
            sqlx::query(
                "UPDATE finance_parties SET name='Exit customer renamed' WHERE id='party-1'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let third = invoice_page(&pool, "company", query("", "", "", "", None, None))
                .await
                .unwrap();
            assert_eq!(third.items[0]["party_name"], "Exit customer renamed");
            let aging_third =
                invoice_aging(&pool, "company", "receivable", "2026-11-04", Some("chart"))
                    .await
                    .unwrap();
            let renamed = aging_third
                .iter()
                .find(|row| row.get("id").and_then(serde_json::Value::as_str) == Some("inv-1"))
                .unwrap();
            assert_eq!(renamed["party_name"], "Exit customer renamed");
        })
    });
}

#[test]
fn journal_list_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let first = journal_list(&pool, "company", Some("chart"), "all", None)
                .await
                .unwrap();
            assert_eq!(first.chart["id"], "chart");
            let journal_ids: Vec<&str> = first
                .journals
                .iter()
                .filter_map(|row| row.get("id").and_then(serde_json::Value::as_str))
                .collect();
            assert_eq!(journal_ids, vec!["journal-exitdetail", "journal-aging"]);
            let account_ids: Vec<&str> = first
                .accounts
                .iter()
                .filter_map(|row| row.get("id").and_then(serde_json::Value::as_str))
                .collect();
            assert_eq!(account_ids, vec!["cash", "ar", "sales"]);
            assert!(
                first
                    .periods
                    .iter()
                    .any(|row| row.get("id").and_then(serde_json::Value::as_str) == Some("period"))
            );
            assert!(first.next_cursor.is_none());
            let second = journal_list(&pool, "company", Some("chart"), "all", None)
                .await
                .unwrap();
            assert_eq!(
                serde_json::to_value(&first).unwrap(),
                serde_json::to_value(&second).unwrap()
            );
            let drafts = journal_list(&pool, "company", Some("chart"), "draft", None)
                .await
                .unwrap();
            assert_eq!(drafts.journals.len(), 1);
            assert_eq!(drafts.journals[0]["id"], "journal-exitdetail");
            let book = journal_list(&pool, "company", Some("book-chart"), "all", None)
                .await
                .unwrap();
            assert_eq!(book.journals.len(), 0);
            let foreign = journal_list(&pool, "foreign", Some("chart-f"), "all", None)
                .await
                .unwrap();
            assert_eq!(foreign.chart["id"], "chart-f");
            assert_eq!(foreign.journals.len(), 1);
            assert_eq!(foreign.journals[0]["id"], "journal-f");
            denied(
                journal_list(&pool, "company", Some("chart-f"), "all", None)
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "CHART_NOT_FOUND",
            );
            denied(
                journal_list(&pool, "company", Some("no-such-chart"), "all", None)
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "CHART_NOT_FOUND",
            );
            denied(
                journal_list(&pool, "ghost", None, "all", None)
                    .await
                    .unwrap_err(),
                FailureKind::Conflict,
                "CHART_REQUIRED",
            );
            denied(
                journal_list(&pool, "", None, "all", None)
                    .await
                    .unwrap_err(),
                FailureKind::Unavailable,
                "FINANCE_JOURNAL_LIST_UNAVAILABLE",
            );
            denied(
                journal_list(&pool, "company", Some("chart"), "all", Some("bogus"))
                    .await
                    .unwrap_err(),
                FailureKind::InvalidInput,
                "FINANCE_JOURNAL_CURSOR_INVALID",
            );
            sqlx::query(
                "UPDATE finance_journals SET memo='Exit journal updated' WHERE id='journal-exitdetail'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let third = journal_list(&pool, "company", Some("chart"), "all", None)
                .await
                .unwrap();
            let updated = third
                .journals
                .iter()
                .find(|row| {
                    row.get("id").and_then(serde_json::Value::as_str) == Some("journal-exitdetail")
                })
                .unwrap();
            assert_eq!(updated["memo"], "Exit journal updated");
        })
    });
}

#[test]
fn journal_detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let first = journal_detail(&pool, actor("company"), "journal-exitdetail")
                .await
                .unwrap();
            assert_eq!(
                first.journal.get("id"),
                Some(&FinanceLedgerValue::Text("journal-exitdetail".into()))
            );
            assert_eq!(
                first.journal.get("company_id"),
                Some(&FinanceLedgerValue::Text("company".into()))
            );
            assert_eq!(
                first.journal.get("memo"),
                Some(&FinanceLedgerValue::Text("Exit journal".into()))
            );
            assert_eq!(first.lines.len(), 2);
            assert_eq!(
                first.lines[0].get("name"),
                Some(&FinanceLedgerValue::Text("Cash".into()))
            );
            assert_eq!(
                first.lines[0].get("code"),
                Some(&FinanceLedgerValue::Text("100".into()))
            );
            assert!(first.history.is_empty());
            let second = journal_detail(&pool, actor("company"), "journal-exitdetail")
                .await
                .unwrap();
            assert_eq!(first, second);
            denied(
                journal_detail(&pool, actor("foreign"), "journal-exitdetail")
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "JOURNAL_NOT_FOUND",
            );
            denied(
                journal_detail(&pool, actor("company"), "journal-missing")
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "JOURNAL_NOT_FOUND",
            );
            denied(
                journal_detail(&pool, actor("company"), "journal-book1")
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "JOURNAL_NOT_FOUND",
            );
            sqlx::query(
                "UPDATE finance_journals SET memo='Exit journal updated' WHERE id='journal-exitdetail'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let third = journal_detail(&pool, actor("company"), "journal-exitdetail")
                .await
                .unwrap();
            assert_eq!(
                third.journal.get("memo"),
                Some(&FinanceLedgerValue::Text("Exit journal updated".into()))
            );
            assert_eq!(third.lines.len(), 2);
        })
    });
}

#[test]
fn journal_workspace_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let first = journal_workspace(&pool, actor("company"), "journal-exitdetail")
                .await
                .unwrap();
            assert_eq!(
                first.journal.get("id"),
                Some(&FinanceLedgerValue::Text("journal-exitdetail".into()))
            );
            assert_eq!(
                first.chart.get("id"),
                Some(&FinanceLedgerValue::Text("chart".into()))
            );
            let account_ids: Vec<String> = first
                .accounts
                .iter()
                .filter_map(|row| match row.get("id") {
                    Some(FinanceLedgerValue::Text(id)) => Some(id.clone()),
                    _ => None,
                })
                .collect();
            assert_eq!(
                account_ids,
                vec!["cash".to_owned(), "ar".to_owned(), "sales".to_owned()]
            );
            assert!(
                first.periods.iter().any(|row| {
                    row.get("id") == Some(&FinanceLedgerValue::Text("period".into()))
                })
            );
            assert!(first.dimensions.is_empty());
            assert_eq!(first.lines.len(), 2);
            let second = journal_workspace(&pool, actor("company"), "journal-exitdetail")
                .await
                .unwrap();
            assert_eq!(first, second);
            denied(
                journal_workspace(&pool, actor("foreign"), "journal-exitdetail")
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "JOURNAL_NOT_FOUND",
            );
            denied(
                journal_workspace(&pool, actor("company"), "journal-missing")
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "JOURNAL_NOT_FOUND",
            );
            denied(
                journal_workspace(&pool, actor("company"), "journal-book1")
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "JOURNAL_NOT_FOUND",
            );
            sqlx::query("UPDATE finance_accounts SET name='Cash updated' WHERE id='cash'")
                .execute(pool.raw())
                .await
                .unwrap();
            let third = journal_workspace(&pool, actor("company"), "journal-exitdetail")
                .await
                .unwrap();
            assert_eq!(
                third.accounts[0].get("name"),
                Some(&FinanceLedgerValue::Text("Cash updated".into()))
            );
            assert_eq!(
                third.chart.get("id"),
                Some(&FinanceLedgerValue::Text("chart".into()))
            );
        })
    });
}

#[test]
fn accounting_profiles_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let first = profiles(&pool, "company", granted()).await.unwrap();
            assert_eq!(first.len(), 1);
            assert_eq!(first[0]["id"], "profile-1");
            assert_eq!(first[0]["chart_name"], "Primary");
            assert_eq!(first[0]["standard"], "TFRS for NPAEs");
            let second = profiles(&pool, "company", granted()).await.unwrap();
            assert_eq!(first, second);
            let foreign = profiles(&pool, "foreign", granted()).await.unwrap();
            assert_eq!(foreign.len(), 1);
            assert_eq!(foreign[0]["id"], "profile-f");
            let ghost = profiles(&pool, "ghost", granted()).await.unwrap();
            assert!(ghost.is_empty());
            denied(
                profiles(
                    &pool,
                    "company",
                    ReadFacts {
                        has_permission: false,
                        purchased: true,
                        enforcement_disabled: false,
                    },
                )
                .await
                .unwrap_err(),
                FailureKind::Forbidden,
                "FINANCE_PERMISSION_REQUIRED",
            );
            denied(
                profiles(
                    &pool,
                    "company",
                    ReadFacts {
                        has_permission: true,
                        purchased: false,
                        enforcement_disabled: false,
                    },
                )
                .await
                .unwrap_err(),
                FailureKind::Forbidden,
                "PACKAGE_REQUIRED",
            );
            denied(
                profiles(&pool, "", granted()).await.unwrap_err(),
                FailureKind::Unavailable,
                "FINANCE_ACCOUNTING_PROFILES_LIST_UNAVAILABLE",
            );
            sqlx::query("UPDATE finance_charts SET name='Primary renamed' WHERE id='chart'")
                .execute(pool.raw())
                .await
                .unwrap();
            let third = profiles(&pool, "company", granted()).await.unwrap();
            assert_eq!(third.len(), 1);
            assert_eq!(third[0]["chart_name"], "Primary renamed");
        })
    });
}
