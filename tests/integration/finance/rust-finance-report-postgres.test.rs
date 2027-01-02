//! Actual native Finance trial balance and statements over leased PostgreSQL,
//! current Account/IAM authority and historical base ledger amounts.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod facts;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_platform_composition::finance_journal_detail::*;
use erpx_platform_composition::finance_journal_detail_http::*;
use erpx_platform_composition::finance_journal_review::FinanceJournalEnvironment;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use facts::{Prepared, account, setup};
use std::sync::Arc;
use tower::ServiceExt;

fn service(p: &Prepared) -> FinanceJournalDetailService<facts::TestClock> {
    FinanceJournalDetailService::new(
        p.authorizer.clone(),
        FinanceJournalReadConfiguration::new(
            FinanceJournalEnvironment::Development,
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
            Arc::new(current_package_catalogue().unwrap()),
        )
        .unwrap(),
        p.system.scenario.clock.clone(),
    )
}

fn owned_maker(
    p: &Prepared,
) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, erpx_platform_shared_server::public::BusinessError>
+ Send
+ 'static {
    let request = p.maker_selection.clone();
    move || Ok(request)
}

async fn seed_draft(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES\
         ('equity','company','chart','3000','Opening equity','equity','THB',0,'none','active',1,0,0),\
         ('rent','company','chart','5000','Rent expense','expense','THB',0,'none','active',1,0,0) ON CONFLICT DO NOTHING;\
         UPDATE finance_accounts SET currency='THB' WHERE company_id='company' AND id IN ('cash','sales');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    let journals = [
        (
            "report-jan",
            "J-REPORT-JAN",
            "2026-01-10",
            "manual",
            "2026-01-01",
            "2026-01-31",
        ),
        (
            "report-feb",
            "J-REPORT-FEB",
            "2026-02-10",
            "manual",
            "2026-02-01",
            "2026-02-28",
        ),
        (
            "report-opening",
            "J-REPORT-OPEN",
            "2025-12-31",
            "manual",
            "2025-12-01",
            "2025-12-31",
        ),
        (
            "report-close",
            "J-REPORT-CLOSE",
            "2026-03-31",
            "fiscal_close",
            "2026-03-01",
            "2026-03-31",
        ),
    ];
    for (id, number, date, source, start, end) in journals {
        let period_id = if id == "report-jan" {
            "period".to_owned()
        } else {
            format!("{id}-period")
        };
        sqlx::query(
            "INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at)VALUES($1,'company',$2,$3,$4,0) ON CONFLICT DO NOTHING",
        )
        .bind(&period_id)
        .bind(format!("Period {number}"))
        .bind(start)
        .bind(end)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,memo,status,version,created_by,posted_by,posted_at,created_at,updated_at)VALUES($1,'company','chart',$2,$3,$4,'THB',$5,'Report','draft',1,'fixture-a','fixture-b',0,0,0) ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(&period_id)
        .bind(number)
        .bind(date)
        .bind(source)
        .execute(pool.raw())
        .await
        .unwrap();
    }
    let lines = [
        ("report-jan-cash", "report-jan", "cash", 100_000i64, 0i64),
        ("report-jan-sales", "report-jan", "sales", 0, 100_000),
        ("report-feb-rent", "report-feb", "rent", 20_000, 0),
        ("report-feb-cash", "report-feb", "cash", 0, 20_000),
        ("report-opening-cash", "report-opening", "cash", 50_000, 0),
        (
            "report-opening-equity",
            "report-opening",
            "equity",
            0,
            50_000,
        ),
        ("report-close-sales", "report-close", "sales", 100_000, 0),
        ("report-close-equity", "report-close", "equity", 0, 100_000),
    ];
    for (index, (id, journal, account, debit, credit)) in lines.into_iter().enumerate() {
        sqlx::query(
            "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal)VALUES($1,$2,$3,'Report',$4,$5,$4,$5,'{}',$6)",
        )
        .bind(id)
        .bind(journal)
        .bind(account)
        .bind(debit)
        .bind(credit)
        .bind(index as i64)
        .execute(pool.raw())
        .await
        .unwrap();
    }
}

async fn post_seed(pool: &DatabasePool) {
    sqlx::query(
        "UPDATE finance_journals SET status='posted' WHERE id IN ('report-jan','report-feb','report-opening','report-close')",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed(pool: &DatabasePool) {
    seed_draft(pool).await;
    post_seed(pool).await;
}

#[tokio::test]
async fn report_reads_trial_balance_and_statements() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        seed(&p.system.holdings[0]).await;
        let report = service(&p)
            .finance_report(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                Some("chart".into()),
                Some("period".into()),
                None,
                None,
            )
            .await
            .unwrap();
        assert_eq!(report.data.dates.start_date.as_deref(), Some("2026-01-01"));
        assert_eq!(report.data.dates.end_date.as_deref(), Some("2026-01-31"));
        assert_eq!(report.data.balance_sheet.assets, "1500.00");
        assert_eq!(report.data.balance_sheet.equity, "1500.00");
        assert_eq!(report.data.balance_sheet.recorded_equity, "500.00");
        assert_eq!(report.data.balance_sheet.unclosed_profit, "1000.00");
        assert_eq!(report.data.profit_and_loss.revenue, "1000.00");
        assert_eq!(report.data.profit_and_loss.expenses, "0.00");
        assert_eq!(report.data.profit_and_loss.net_profit, "1000.00");
        assert_eq!(report.data.trial_balance.len(), 2);
        let cash = report
            .data
            .trial_balance
            .iter()
            .find(|row| row["id"] == "cash")
            .unwrap();
        assert_eq!(cash["debit"], "100000");
        assert_eq!(cash["balance"], "100000");

        let february = service(&p)
            .finance_report(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                Some("chart".into()),
                None,
                Some("2026-01-01".into()),
                Some("2026-02-28".into()),
            )
            .await
            .unwrap();
        assert_eq!(february.data.profit_and_loss.revenue, "1000.00");
        assert_eq!(february.data.profit_and_loss.expenses, "200.00");
        assert_eq!(february.data.profit_and_loss.net_profit, "800.00");
        assert_eq!(february.data.balance_sheet.assets, "1300.00");
        assert_eq!(february.data.balance_sheet.equity, "1300.00");

        // Fiscal-close journals are excluded from the P&L but retained in the
        // balance sheet.
        let march = service(&p)
            .finance_report(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                Some("chart".into()),
                None,
                Some("2026-01-01".into()),
                Some("2026-03-31".into()),
            )
            .await
            .unwrap();
        assert_eq!(march.data.profit_and_loss.revenue, "1000.00");
        assert_eq!(march.data.profit_and_loss.expenses, "200.00");
        assert_eq!(march.data.profit_and_loss.net_profit, "800.00");
        assert_eq!(march.data.balance_sheet.assets, "1300.00");
        assert_eq!(march.data.balance_sheet.recorded_equity, "1500.00");
        assert_eq!(march.data.balance_sheet.unclosed_profit, "-200.00");

        // Chart and Company isolation.
        let other_chart = service(&p)
            .finance_report(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                Some("book-chart".into()),
                None,
                Some("2026-01-01".into()),
                Some("2026-02-28".into()),
            )
            .await
            .unwrap();
        assert!(other_chart.data.trial_balance.is_empty());
        assert_eq!(other_chart.data.balance_sheet.assets, "0.00");
        assert_eq!(other_chart.data.profit_and_loss.revenue, "0.00");
        match service(&p)
            .finance_report(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                Some("chart".into()),
                None,
                Some("2026-03-01".into()),
                Some("2026-02-01".into()),
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => {
                assert_eq!(error.code, "FINANCE_REPORT_QUERY_INVALID");
            }
            other => panic!("inverted range must fail: {other:?}"),
        }
    })
    .await;
}

#[tokio::test]
async fn report_excludes_foreign_company_rows_on_matching_dates() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed_draft(pool).await;
        sqlx::raw_sql(
            "INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at)VALUES('foreign-period','foreign-company','Foreign January','2026-01-01','2026-01-31',0);INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES('foreign-cash','foreign-company','chart','999','Foreign cash','asset','THB',0,'none','active',1,0,0);INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,memo,status,version,created_by,posted_by,posted_at,created_at,updated_at)VALUES('report-foreign','foreign-company','chart','foreign-period','J-REPORT-FOREIGN','2026-01-15','THB','manual','Foreign','posted',1,'fixture-a','fixture-b',0,0,0);INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal)VALUES('report-foreign-cash','report-foreign','cash','Foreign',700000,0,700000,0,'{}',0),('report-foreign-sales','report-foreign','sales','Foreign',0,700000,0,700000,'{}',1),('report-jan-foreign','report-jan','foreign-cash','Foreign',500000,0,500000,0,'{}',8);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        post_seed(pool).await;
        let report = service(&p)
            .finance_report(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                Some("chart".into()),
                None,
                Some("2026-01-01".into()),
                Some("2026-01-31".into()),
            )
            .await
            .unwrap();
        assert_eq!(report.data.trial_balance.len(), 2);
        assert!(report
            .data
            .trial_balance
            .iter()
            .all(|row| row["id"] != "foreign-cash"));
        let cash = report
            .data
            .trial_balance
            .iter()
            .find(|row| row["id"] == "cash")
            .unwrap();
        assert_eq!(cash["debit"], "100000");
        assert_eq!(report.data.balance_sheet.assets, "1500.00");
        assert_eq!(report.data.profit_and_loss.revenue, "1000.00");
        assert_eq!(report.data.profit_and_loss.net_profit, "1000.00");
    })
    .await;
}

#[tokio::test]
async fn report_excludes_cross_chart_account_on_chart_journal() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed_draft(pool).await;
        sqlx::query(
            "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal)VALUES('report-jan-cross-chart','report-jan','book-cash','Cross-chart',500000,0,500000,0,'{}',8)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        post_seed(pool).await;
        let report = service(&p)
            .finance_report(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                Some("chart".into()),
                None,
                Some("2026-01-01".into()),
                Some("2026-01-31".into()),
            )
            .await
            .unwrap();
        assert_eq!(report.data.trial_balance.len(), 2);
        assert!(report
            .data
            .trial_balance
            .iter()
            .all(|row| row["id"] != "book-cash"));
        let cash = report
            .data
            .trial_balance
            .iter()
            .find(|row| row["id"] == "cash")
            .unwrap();
        assert_eq!(cash["debit"], "100000");
        assert_eq!(report.data.balance_sheet.assets, "1500.00");
        assert_eq!(report.data.profit_and_loss.revenue, "1000.00");
        assert_eq!(report.data.profit_and_loss.net_profit, "1000.00");
    })
    .await;
}

#[tokio::test]
async fn report_http_route_accepts_real_session() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        seed(&p.system.holdings[0]).await;
        let app = finance_journal_read_router(
            Arc::new(account::fixture::account::policy()),
            account::fixture::account::holding_registry(),
            Arc::new(FinanceJournalReadScopeHeaders),
            vec![FinanceJournalReadTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                service: Arc::new(service(&p)),
            }],
        )
        .unwrap();
        let request = Request::builder()
            .method("GET")
            .uri("/api/v1/holdings/acme/finance/reports?chart=chart&periodId=period")
            .header("host", "acme.example.test")
            .header(
                "cookie",
                format!("__Host-erpx-product={}", p.maker_token.expose()),
            )
            .header("origin", "https://acme.example.test")
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "finance-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["data"]["balanceSheet"]["assets"], "1500.00");
        assert_eq!(value["data"]["profitAndLoss"]["netProfit"], "1000.00");
        assert_eq!(value["data"]["trialBalance"].as_array().unwrap().len(), 2);

        let invalid = Request::builder()
            .method("GET")
            .uri("/api/v1/holdings/acme/finance/reports?startDate=2026-03-01&endDate=2026-02-01")
            .header("host", "acme.example.test")
            .header(
                "cookie",
                format!("__Host-erpx-product={}", p.maker_token.expose()),
            )
            .header("origin", "https://acme.example.test")
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "finance-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.oneshot(invalid).await.unwrap().status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    })
    .await;
}

async fn account_lines(
    p: &Prepared,
    account: &str,
    chart: Option<&str>,
    period: Option<&str>,
    start: Option<&str>,
    end: Option<&str>,
    exclude: Option<bool>,
    page: i64,
) -> Result<
    erpx_finance_server::public::finance_reports::FinancialReportAccountLines,
    erpx_platform_runtime_server::public::postgres::PgTransactionError<
        erpx_platform_shared_server::public::BusinessError,
    >,
> {
    service(p)
        .finance_report_account_lines(
            "acme.example.test",
            p.maker.clone(),
            owned_maker(p),
            account.to_owned(),
            chart.map(str::to_owned),
            period.map(str::to_owned),
            start.map(str::to_owned),
            end.map(str::to_owned),
            exclude,
            page,
        )
        .await
        .map(|response| response.data)
}

fn line_balance(lines: &[serde_json::Value]) -> i128 {
    lines
        .iter()
        .map(|line| {
            line["debit_minor"].as_i64().unwrap() as i128
                - line["credit_minor"].as_i64().unwrap() as i128
        })
        .sum()
}

fn money_minor(value: &str) -> i128 {
    let (sign, value) = match value.strip_prefix('-') {
        Some(rest) => (-1i128, rest),
        None => (1, value),
    };
    let (whole, fraction) = value.split_once('.').unwrap();
    sign * (whole.parse::<i128>().unwrap() * 100 + fraction.parse::<i128>().unwrap())
}

fn trial_balance(rows: &[serde_json::Value], account: &str) -> i128 {
    rows.iter().find(|row| row["id"] == account).unwrap()["balance"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

async fn seed_cash_pages(pool: &DatabasePool) {
    for index in 0..35 {
        let journal = format!("report-page-{index:02}");
        sqlx::query(
            "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,memo,status,version,created_by,posted_by,posted_at,created_at,updated_at)VALUES($1,'company','chart','period',$2,'2026-01-15','THB','manual','Page','draft',1,'fixture-a','fixture-b',0,0,0)",
        )
        .bind(&journal)
        .bind(format!("J-PAGE-{index:02}"))
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal)VALUES($1,$2,'cash','Page',100,0,100,0,'{}',0),($3,$2,'equity','Page',0,100,0,100,'{}',1)",
        )
        .bind(format!("{journal}-cash"))
        .bind(&journal)
        .bind(format!("{journal}-equity"))
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query("UPDATE finance_journals SET status='posted' WHERE id=$1")
            .bind(&journal)
            .execute(pool.raw())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn report_account_lines_reconcile_close_exclusion_against_totals() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        seed(&p.system.holdings[0]).await;
        let report = service(&p)
            .finance_report(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                Some("chart".into()),
                None,
                Some("2026-01-01".into()),
                Some("2026-03-31".into()),
            )
            .await
            .unwrap();
        let sales = account_lines(
            &p,
            "sales",
            Some("chart"),
            None,
            Some("2026-01-01"),
            Some("2026-03-31"),
            None,
            1,
        )
        .await
        .unwrap();
        assert_eq!(sales.account_id, "sales");
        assert_eq!(sales.chart_id, "chart");
        assert_eq!(sales.category, "revenue");
        assert!(sales.exclude_year_close);
        assert_eq!(sales.dates.start_date.as_deref(), Some("2026-01-01"));
        assert_eq!(sales.dates.end_date.as_deref(), Some("2026-03-31"));
        assert_eq!(sales.page, 1);
        assert!(!sales.has_next);
        assert_eq!(sales.lines.len(), 1);
        assert_eq!(sales.lines[0]["id"], "report-jan-sales");
        assert_eq!(sales.lines[0]["journal_id"], "report-jan");
        assert_eq!(
            line_balance(&sales.lines),
            -money_minor(&report.data.profit_and_loss.revenue)
        );

        let sales_excluded = account_lines(
            &p,
            "sales",
            Some("chart"),
            None,
            Some("2026-01-01"),
            Some("2026-03-31"),
            Some(true),
            1,
        )
        .await
        .unwrap();
        assert!(sales_excluded.exclude_year_close);
        assert_eq!(sales_excluded.lines, sales.lines);

        let sales_included = account_lines(
            &p,
            "sales",
            Some("chart"),
            None,
            Some("2026-01-01"),
            Some("2026-03-31"),
            Some(false),
            1,
        )
        .await
        .unwrap();
        assert!(!sales_included.exclude_year_close);
        assert_eq!(sales_included.lines.len(), 2);
        assert_eq!(sales_included.lines[0]["id"], "report-close-sales");
        assert_eq!(sales_included.lines[0]["journal_id"], "report-close");
        assert_eq!(sales_included.lines[1]["id"], "report-jan-sales");
        assert_eq!(
            line_balance(&sales_included.lines),
            trial_balance(&report.data.trial_balance, "sales")
        );

        let cash = account_lines(
            &p,
            "cash",
            Some("chart"),
            None,
            Some("2026-01-01"),
            Some("2026-03-31"),
            None,
            1,
        )
        .await
        .unwrap();
        assert_eq!(cash.category, "asset");
        assert!(!cash.exclude_year_close);
        assert_eq!(cash.lines.len(), 2);
        assert_eq!(
            line_balance(&cash.lines),
            trial_balance(&report.data.trial_balance, "cash")
        );

        let cash_excluded = account_lines(
            &p,
            "cash",
            Some("chart"),
            None,
            Some("2026-01-01"),
            Some("2026-03-31"),
            Some(true),
            1,
        )
        .await
        .unwrap();
        assert!(cash_excluded.exclude_year_close);
        assert_eq!(cash_excluded.lines, cash.lines);

        let cash_all = account_lines(&p, "cash", Some("chart"), None, None, None, None, 1)
            .await
            .unwrap();
        assert_eq!(cash_all.lines.len(), 3);
        assert_eq!(line_balance(&cash_all.lines), 130_000);

        let equity_included = account_lines(
            &p,
            "equity",
            Some("chart"),
            None,
            Some("2026-01-01"),
            Some("2026-03-31"),
            None,
            1,
        )
        .await
        .unwrap();
        assert_eq!(equity_included.category, "equity");
        assert!(!equity_included.exclude_year_close);
        assert_eq!(equity_included.lines.len(), 1);
        assert_eq!(equity_included.lines[0]["id"], "report-close-equity");
        assert_eq!(
            line_balance(&equity_included.lines),
            trial_balance(&report.data.trial_balance, "equity")
        );

        let equity_excluded = account_lines(
            &p,
            "equity",
            Some("chart"),
            None,
            Some("2026-01-01"),
            Some("2026-03-31"),
            Some(true),
            1,
        )
        .await
        .unwrap();
        assert!(equity_excluded.lines.is_empty());

        let sales_period = account_lines(
            &p,
            "sales",
            Some("chart"),
            Some("period"),
            None,
            None,
            Some(false),
            1,
        )
        .await
        .unwrap();
        assert_eq!(sales_period.dates.start_date.as_deref(), Some("2026-01-01"));
        assert_eq!(sales_period.dates.end_date.as_deref(), Some("2026-01-31"));
        assert_eq!(sales_period.lines.len(), 1);
        assert_eq!(sales_period.lines[0]["journal_id"], "report-jan");
    })
    .await;
}

#[tokio::test]
async fn report_account_lines_company_and_chart_guards() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        facts::business(
            account_lines(
                &p,
                "sales",
                Some("book-chart"),
                None,
                Some("2026-01-01"),
                Some("2026-01-31"),
                None,
                1,
            )
            .await,
            "ACCOUNT_NOT_FOUND",
        );
        facts::business(
            account_lines(&p, "book-cash", Some("chart"), None, None, None, None, 1).await,
            "ACCOUNT_NOT_FOUND",
        );
        let book_cash = account_lines(
            &p,
            "book-cash",
            Some("book-chart"),
            None,
            None,
            None,
            None,
            1,
        )
        .await
        .unwrap();
        assert_eq!(book_cash.chart_id, "book-chart");
        assert_eq!(book_cash.category, "asset");
        assert!(book_cash.lines.is_empty());
        facts::business(
            account_lines(&p, "no-such-account", None, None, None, None, None, 1).await,
            "ACCOUNT_NOT_FOUND",
        );
        facts::business(
            account_lines(&p, "bad id!", None, None, None, None, None, 1).await,
            "FINANCE_REPORT_QUERY_INVALID",
        );
        facts::business(
            account_lines(&p, "cash", Some("chart"), None, None, None, None, 0).await,
            "FINANCE_REPORT_QUERY_INVALID",
        );
        facts::business(
            account_lines(
                &p,
                "cash",
                Some("chart"),
                None,
                Some("2026-03-01"),
                Some("2026-02-01"),
                None,
                1,
            )
            .await,
            "FINANCE_REPORT_QUERY_INVALID",
        );
        facts::business(
            account_lines(&p, "cash", Some("chart"), Some("no-period"), None, None, None, 1)
                .await,
            "PERIOD_NOT_FOUND",
        );
        sqlx::raw_sql(
            "INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at)VALUES('foreign-period','foreign-company','Foreign January','2026-01-01','2026-01-31',0);INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES('foreign-cash','foreign-company','chart','999','Foreign cash','asset','THB',0,'none','active',1,0,0);INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,memo,status,version,created_by,posted_by,posted_at,created_at,updated_at)VALUES('report-foreign','foreign-company','chart','foreign-period','J-REPORT-FOREIGN','2026-01-15','THB','manual','Foreign','posted',1,'fixture-a','fixture-b',0,0,0);INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal)VALUES('report-foreign-cash','report-foreign','cash','Foreign',700000,0,700000,0,'{}',0);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        facts::business(
            account_lines(&p, "foreign-cash", Some("chart"), None, None, None, None, 1).await,
            "ACCOUNT_NOT_FOUND",
        );
        let cash = account_lines(
            &p,
            "cash",
            Some("chart"),
            None,
            Some("2026-01-01"),
            Some("2026-01-31"),
            Some(false),
            1,
        )
        .await
        .unwrap();
        assert_eq!(cash.lines.len(), 1);
        assert_eq!(cash.lines[0]["id"], "report-jan-cash");
        assert_eq!(line_balance(&cash.lines), 100_000);
    })
    .await;
}

#[tokio::test]
async fn report_account_lines_pagination_reconciles_to_trial_balance() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        seed_cash_pages(pool).await;
        let first = account_lines(
            &p,
            "cash",
            Some("chart"),
            None,
            Some("2026-01-01"),
            Some("2026-01-31"),
            Some(false),
            1,
        )
        .await
        .unwrap();
        assert_eq!(first.page, 1);
        assert_eq!(first.lines.len(), 30);
        assert!(first.has_next);
        assert_eq!(first.lines[0]["id"], "report-page-00-cash");
        assert_eq!(first.lines[0]["journal_id"], "report-page-00");
        assert_eq!(first.lines[29]["id"], "report-page-29-cash");
        let second = account_lines(
            &p,
            "cash",
            Some("chart"),
            None,
            Some("2026-01-01"),
            Some("2026-01-31"),
            Some(false),
            2,
        )
        .await
        .unwrap();
        assert_eq!(second.page, 2);
        assert_eq!(second.lines.len(), 6);
        assert!(!second.has_next);
        assert_eq!(second.lines[0]["id"], "report-page-30-cash");
        assert_eq!(second.lines[5]["id"], "report-jan-cash");
        let all_ids: std::collections::BTreeSet<&str> = first
            .lines
            .iter()
            .chain(second.lines.iter())
            .map(|line| line["id"].as_str().unwrap())
            .collect();
        assert_eq!(all_ids.len(), 36);
        assert_eq!(
            line_balance(&first.lines) + line_balance(&second.lines),
            103_500
        );
        let third = account_lines(
            &p,
            "cash",
            Some("chart"),
            None,
            Some("2026-01-01"),
            Some("2026-01-31"),
            Some(false),
            3,
        )
        .await
        .unwrap();
        assert!(third.lines.is_empty());
        assert!(!third.has_next);
        let report = service(&p)
            .finance_report(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                Some("chart".into()),
                None,
                Some("2026-01-01".into()),
                Some("2026-01-31".into()),
            )
            .await
            .unwrap();
        assert_eq!(trial_balance(&report.data.trial_balance, "cash"), 103_500);
        let excluded_first = account_lines(
            &p,
            "cash",
            Some("chart"),
            None,
            Some("2026-01-01"),
            Some("2026-01-31"),
            Some(true),
            1,
        )
        .await
        .unwrap();
        assert_eq!(excluded_first.lines.len(), 30);
        assert!(excluded_first.has_next);
        assert_eq!(excluded_first.lines[0]["id"], "report-page-00-cash");
    })
    .await;
}
