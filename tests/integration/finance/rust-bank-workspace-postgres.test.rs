//! Native Finance bank workspace read over leased PostgreSQL: exact Company,
//! chart, cursor, unmatched-payment and selected-movement evidence.
#![allow(dead_code)]
#[path = "../../support/runtime/private-session-config.rs"]
mod private_fixture;
#[path = "../../support/finance/review-composition.rs"]
mod review;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_finance_server::public::FinanceActor;
use erpx_finance_server::public::bank_workspace::{BankWorkspaceQuery, read_bank_workspace};
use erpx_identity_access_server::public::SystemAuthenticationSecrets;
use erpx_identity_access_server::public::account_holding_bindings::{
    ConfiguredAccountHolding, ConfiguredHoldingRegistry,
};
use erpx_platform_composition::finance_bank_workspace::{
    BankWorkspaceScopeHeaders, FinanceBankWorkspaceConfiguration, FinanceBankWorkspaceService,
    FinanceBankWorkspaceTarget, finance_bank_workspace_router,
};
use erpx_platform_composition::private_development_api::{
    DevelopmentApiConfiguration, assemble_development_api,
};
use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};
use std::collections::BTreeSet;
use std::sync::Arc;
use tower::ServiceExt;

fn actor(user: &str) -> FinanceActor {
    FinanceActor {
        user_id: UserId::new(user).unwrap(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        assignment_id: AssignmentId::new("bank-workspace-fixture").unwrap(),
    }
}

async fn seed(p: &review::Prepared) {
    let pool = &p.system.holdings[0];
    sqlx::raw_sql(
        "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES\
         ('bank','company','chart','1000','Operating bank','asset','THB',1,'bank','active',1,0,0),\
         ('idle-bank','company','chart','1001','Idle bank','asset','THB',1,'bank','inactive',1,0,0),\
         ('receivable','company','chart','1100','Trade receivable','asset','THB',1,'receivable','active',1,0,0),\
         ('book-bank','company','book-chart','1000','Secondary bank','asset','THB',1,'bank','active',1,0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,posted_by,posted_at,created_at,updated_at)VALUES\
         ('bank-journal','company','chart','period','J-BANK-WS','2026-01-01','THB','posted','fixture-a','fixture-a',0,0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_payments(id,company_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,version,created_by,created_at,updated_at)VALUES\
         ('payment-unmatched-released','company','receipt','RC-WS-1','2026-01-20','THB',1500,1500,'bank','released','bank-journal',2,'fixture-a',0,0),\
         ('payment-unmatched-settled','company','payment','PM-WS-2','2026-01-19','THB',900,0,'bank','settled','bank-journal',2,'fixture-a',0,0),\
         ('payment-matched','company','receipt','RC-WS-3','2026-01-18','THB',1500,1500,'bank','released','bank-journal',2,'fixture-a',0,0),\
         ('payment-draft','company','receipt','RC-WS-4','2026-01-17','THB',1500,1500,'bank','draft','bank-journal',2,'fixture-a',0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,source_hash,version,imported_by,created_at)\
         SELECT 'stmt-'||lpad(g::text,3,'0'),'company','bank','ST-'||g,to_char(date '2026-01-01' + g,'YYYY-MM-DD'),0,0,'ws-hash-'||g,1,'fixture-a',0 \
         FROM generate_series(1,35) g;\
         INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,version)VALUES\
         ('txn-matched','stmt-001','company','2026-02-01','EXT-MATCHED','Matched movement',1500,'THB','matched',2);\
         INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,version)\
         SELECT 'txn-'||lpad(g::text,3,'0'),'stmt-'||lpad(g::text,3,'0'),'company',to_char(date '2026-01-01' + g,'YYYY-MM-DD'),'EXT-'||g,'Workspace movement '||g,1000+g,'THB','unmatched',1 \
         FROM generate_series(1,35) g;\
         UPDATE finance_bank_transactions SET matched_type='payment',matched_id='payment-matched' WHERE id='txn-matched';\
         INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,source_hash,version,imported_by,created_at)VALUES\
         ('book-stmt','company','book-bank','ST-BOOK','2026-01-15',0,0,'ws-hash-book',1,'fixture-a',0);\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at)VALUES\
         ('foreign-chart','foreign','Foreign ledger','THB','fixture-a',0,0);\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES\
         ('foreign-bank','foreign','foreign-chart','1000','Foreign bank','asset','THB',1,'bank','active',1,0,0);\
         INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,source_hash,version,imported_by,created_at)VALUES\
         ('foreign-stmt','foreign','foreign-bank','ST-FOREIGN','2026-01-31',0,0,'ws-hash-foreign',1,'fixture-a',0);\
         INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,version)VALUES\
         ('foreign-txn','foreign-stmt','foreign','2026-01-31','EXT-FOREIGN','Foreign movement',100,'THB','unmatched',1)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    // The reviewed secondary book is committed after the seeded journals so
    // the deferred primary-book projection does not invent secondary journals.
    sqlx::raw_sql(
        "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES\
         ('book-idle-bank','company','book-chart','1001','Secondary idle bank','asset','THB',1,'bank','active',1,0,0),\
         ('book-receivable','company','book-chart','1100','Secondary receivable','asset','THB',1,'receivable','active',1,0,0)\
         ON CONFLICT DO NOTHING;\
         INSERT INTO finance_book_rules(id,company_id,primary_chart_id,secondary_chart_id,effective_date,status,version,prepared_by,reviewed_by,reason,opening_json,opening_hash,opening_period_id,created_at,reviewed_at)VALUES\
         ('ws-rule','company','chart','book-chart','2026-01-01','draft',1,'fixture-a','fixture-b','Synthetic approved secondary book','{}','ws-opening-hash','period',0,0);\
         INSERT INTO finance_book_account_mappings(rule_id,primary_account_id,secondary_account_id)VALUES\
         ('ws-rule','cash','book-cash'),('ws-rule','sales','book-sales'),\
         ('ws-rule','bank','book-bank'),('ws-rule','idle-bank','book-idle-bank'),\
         ('ws-rule','receivable','book-receivable');\
         UPDATE finance_book_rules SET status='approved' WHERE id='ws-rule'",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn ids(rows: &[serde_json::Value]) -> BTreeSet<String> {
    rows.iter()
        .map(|row| row["id"].as_str().unwrap().to_owned())
        .collect()
}

async fn owner_read(p: &review::Prepared, query: &BankWorkspaceQuery) -> serde_json::Value {
    let pool = &p.system.holdings[0];
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .unwrap();
    let data = read_bank_workspace(&mut tx, "company", query)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    serde_json::to_value(data).unwrap()
}

#[tokio::test]
async fn reads_company_chart_cursor_payments_and_selected_transaction() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;

        let first = owner_read(
            &p,
            &BankWorkspaceQuery {
                chart: Some("chart".into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            first["statementPage"]["items"].as_array().unwrap().len(),
            30
        );
        assert_eq!(first["statementPage"]["hasMore"], true);
        assert_eq!(
            first["transactionPage"]["items"].as_array().unwrap().len(),
            30
        );
        assert_eq!(first["accounts"].as_array().unwrap().len(), 0);
        assert_eq!(first["payments"].as_array().unwrap().len(), 0);
        assert!(first["selectedTransaction"].is_null());
        let statements = first["statements"].as_array().unwrap();
        assert!(statements.iter().all(|row| row["company_id"] == "company"));
        assert!(statements.iter().all(|row| row["base_currency"] == "THB"));

        let statement_cursor = first["statementPage"]["nextCursor"]
            .as_str()
            .unwrap()
            .to_owned();
        let transaction_cursor = first["transactionPage"]["nextCursor"]
            .as_str()
            .unwrap()
            .to_owned();
        let second = owner_read(
            &p,
            &BankWorkspaceQuery {
                chart: Some("chart".into()),
                statement_cursor: Some(statement_cursor),
                transaction_cursor: Some(transaction_cursor),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(second["statements"].as_array().unwrap().len(), 5);
        assert_eq!(second["transactions"].as_array().unwrap().len(), 6);
        assert_eq!(second["statementPage"]["hasMore"], false);
        assert!(second["statementPage"]["previousCursor"].as_str().is_some());
        assert!(
            second["transactionPage"]["previousCursor"]
                .as_str()
                .is_some()
        );

        let matched = owner_read(
            &p,
            &BankWorkspaceQuery {
                chart: Some("chart".into()),
                matched_transaction_id: Some("txn-010".into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(matched["selectedTransaction"]["id"], "txn-010");
        assert_eq!(matched["selectedTransaction"]["statement_number"], "ST-10");
        assert_eq!(matched["selectedTransaction"]["bank_account"], "bank");
        let payments = matched["payments"].as_array().unwrap();
        let payment_ids = ids(payments);
        assert_eq!(
            payment_ids,
            ["payment-unmatched-released", "payment-unmatched-settled"]
                .into_iter()
                .map(str::to_owned)
                .collect()
        );

        let accounts = owner_read(
            &p,
            &BankWorkspaceQuery {
                new: Some("1".into()),
                chart: Some("chart".into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            ids(accounts["accounts"].as_array().unwrap()),
            ["bank", "cash"].into_iter().map(str::to_owned).collect()
        );

        let book = owner_read(
            &p,
            &BankWorkspaceQuery {
                chart: Some("book-chart".into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(ids(book["statements"].as_array().unwrap()).len(), 1);
        assert_eq!(book["statements"][0]["id"], "book-stmt");

        let foreign = owner_read(
            &p,
            &BankWorkspaceQuery {
                chart: Some("foreign-chart".into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(foreign["statements"].as_array().unwrap().len(), 0);
        assert_eq!(foreign["transactions"].as_array().unwrap().len(), 0);

        let printing = owner_read(
            &p,
            &BankWorkspaceQuery {
                print: Some("1".into()),
                chart: Some("chart".into()),
                ..Default::default()
            },
        )
        .await;
        assert!(printing["statementPage"].is_null());
        assert!(printing["transactionPage"].is_null());
        assert_eq!(printing["statements"].as_array().unwrap().len(), 35);
        assert_eq!(printing["transactions"].as_array().unwrap().len(), 36);

        let missing = {
            let pool = &p.system.holdings[0];
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            read_bank_workspace(
                &mut tx,
                "company",
                &BankWorkspaceQuery {
                    matched_transaction_id: Some("missing-movement".into()),
                    ..Default::default()
                },
            )
            .await
        };
        match missing {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => {
                assert_eq!(error.code, "BANK_TRANSACTION_NOT_FOUND")
            }
            Err(other) => panic!("expected BANK_TRANSACTION_NOT_FOUND, got {other:?}"),
            Ok(_) => panic!("expected BANK_TRANSACTION_NOT_FOUND, got success"),
        }
    })
    .await;
}

#[tokio::test]
async fn detail_rejects_other_company_account_with_reused_reference() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let pool = &p.system.holdings[0];
        sqlx::raw_sql(
            "INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,source_hash,version,imported_by,created_at)\
             VALUES('cross-stmt','company','foreign-bank','ST-FOREIGN','2026-01-31',0,0,'ws-hash-cross',1,'fixture-a',0);\
             INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,version)\
             VALUES('cross-txn','cross-stmt','company','2026-01-31','EXT-FOREIGN','Cross-company account movement',100,'THB','unmatched',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let listed = owner_read(
            &p,
            &BankWorkspaceQuery {
                print: Some("1".into()),
                ..Default::default()
            },
        )
        .await;
        assert!(!ids(listed["statements"].as_array().unwrap()).contains("cross-stmt"));
        assert!(!ids(listed["transactions"].as_array().unwrap()).contains("cross-txn"));
        for movement in ["cross-txn", "foreign-txn"] {
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            let detail = read_bank_workspace(
                &mut tx,
                "company",
                &BankWorkspaceQuery {
                    matched_transaction_id: Some(movement.into()),
                    ..Default::default()
                },
            )
            .await;
            match detail {
                Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                    error,
                )) => assert_eq!(error.code, "BANK_TRANSACTION_NOT_FOUND", "{movement}"),
                Err(other) => {
                    panic!("expected BANK_TRANSACTION_NOT_FOUND for {movement}, got {other:?}")
                }
                Ok(_) => panic!("expected BANK_TRANSACTION_NOT_FOUND for {movement}, got success"),
            }
        }
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let own = read_bank_workspace(
            &mut tx,
            "foreign",
            &BankWorkspaceQuery {
                matched_transaction_id: Some("foreign-txn".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let selected = own.selected_transaction.unwrap();
        assert_eq!(selected["id"], "foreign-txn");
        assert_eq!(selected["bank_account"], "foreign-bank");
        assert_eq!(selected["statement_number"], "ST-FOREIGN");
    })
    .await;
}

fn service(p: &review::Prepared) -> FinanceBankWorkspaceService<review::TestClock> {
    FinanceBankWorkspaceService::new(
        p.authorizer.clone(),
        FinanceBankWorkspaceConfiguration::new(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
            Arc::new(current_package_catalogue().unwrap()),
        )
        .unwrap(),
        p.system.scenario.clock.clone(),
    )
}

#[tokio::test]
async fn denies_without_the_current_banking_purchase() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let selection = p.maker_selection.clone();
        let result = service(&p)
            .read(
                "acme.example.test",
                p.maker.clone(),
                move || Ok(selection),
                BankWorkspaceQuery::default(),
            )
            .await;
        match result {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => {
                assert_eq!(error.code, "PACKAGE_REQUIRED")
            }
            Err(other) => panic!("expected PACKAGE_REQUIRED, got {other:?}"),
            Ok(_) => panic!("expected PACKAGE_REQUIRED, got success"),
        }
    })
    .await;
}

#[tokio::test]
async fn denies_a_changed_selected_assignment() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        let selection = p.reviewer_selection.clone();
        let result = service(&p)
            .read(
                "acme.example.test",
                p.maker.clone(),
                move || Ok(selection),
                BankWorkspaceQuery::default(),
            )
            .await;
        match result {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => {
                assert!(matches!(
                    error.code,
                    "WORK_CONTEXT_CHANGED" | "WORK_ASSIGNMENT_CHANGED" | "FORBIDDEN"
                ))
            }
            Err(other) => panic!("expected a current-authority denial, got {other:?}"),
            Ok(_) => panic!("expected a current-authority denial, got success"),
        }
    })
    .await;
}

fn router(p: &review::Prepared) -> axum::Router {
    router_for(p, false)
}
fn router_for(p: &review::Prepared, two_companies: bool) -> axum::Router {
    let policy = review::account::fixture::account::policy();
    let registry = ConfiguredHoldingRegistry::new(
        &policy,
        vec![
            ConfiguredAccountHolding {
                holding_id: HoldingId::new("h001").unwrap(),
                slug: "acme".into(),
                write_binding: "HOLDING_H001_DB".into(),
                read_binding: "HOLDING_H001_READ_DB".into(),
                files_binding: "HOLDING_H001_FILES".into(),
            },
            ConfiguredAccountHolding {
                holding_id: HoldingId::new("h002").unwrap(),
                slug: "northstar".into(),
                write_binding: "HOLDING_H002_DB".into(),
                read_binding: "HOLDING_H002_READ_DB".into(),
                files_binding: "HOLDING_H002_FILES".into(),
            },
        ],
    )
    .unwrap();
    let mut targets = vec![FinanceBankWorkspaceTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        service: Arc::new(service(p)),
    }];
    if two_companies {
        targets.push(FinanceBankWorkspaceTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            service: Arc::new(FinanceBankWorkspaceService::new(
                p.authorizer.clone(),
                FinanceBankWorkspaceConfiguration::new(
                    HoldingId::new("h001").unwrap(),
                    CompanyId::new("foreign").unwrap(),
                    Arc::new(current_package_catalogue().unwrap()),
                )
                .unwrap(),
                p.system.scenario.clock.clone(),
            )),
        });
    }
    finance_bank_workspace_router(
        Arc::new(policy),
        Arc::new(registry),
        Arc::new(BankWorkspaceScopeHeaders),
        targets,
    )
    .unwrap()
}

fn get(path: &str, cookie: &str, company: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(path)
        .header("host", "acme.example.test")
        .header("cookie", cookie)
        .header("origin", "https://acme.example.test")
        .header("x-erpx-context-company", company)
        .header("x-erpx-context-assignment", "finance-fixture-a")
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", "3")
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn bank_workspace_http_reads_under_a_normal_finance_session() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let app = router(&p);
        let cookie = format!("__Host-erpx-product={}", p.maker_token.expose());
        let mut legacy = get("/api/v1/holdings/acme/finance/bank", &cookie, "company");
        legacy.headers_mut().remove("x-erpx-context-company");
        let legacy = app.clone().oneshot(legacy).await.unwrap();
        assert_eq!(
            legacy.status(),
            StatusCode::OK,
            "single Company legacy read must remain available without Company header"
        );
        let request = get(
            "/api/v1/holdings/acme/finance/bank?chart=chart&view=unmatched&match=txn-010",
            &cookie,
            "company",
        );
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        for (name, value) in [
            ("cache-control", "private, no-store"),
            ("referrer-policy", "no-referrer"),
            ("x-content-type-options", "nosniff"),
        ] {
            assert_eq!(response.headers().get(name).unwrap(), value);
        }
        let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["data"]["statements"].as_array().unwrap().len(), 30);
        assert_eq!(value["data"]["payments"].as_array().unwrap().len(), 2);
        assert_eq!(value["data"]["selectedTransaction"]["id"], "txn-010");

        let response = app
            .clone()
            .oneshot(get(
                "/api/v1/holdings/acme/finance/bank?match=missing-movement",
                &cookie,
                "company",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["error"]["code"], "BANK_TRANSACTION_NOT_FOUND");

        let response = app
            .oneshot(get(
                "/api/v1/holdings/acme/finance/bank?chart=chart",
                &cookie,
                "foreign",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    })
    .await;
}

#[tokio::test]
async fn bank_workspace_is_reachable_through_the_private_api_boundary() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let mut document = private_fixture::document(&p.system.control, &p.system.holdings).await;
        document["financeJournalReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let configuration = DevelopmentApiConfiguration::parse(&document.to_string()).unwrap();
        let runtime = assemble_development_api(
            configuration,
            p.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let cookie = format!("__Host-erpx-product={}", p.maker_token.expose());
        let request = Request::builder()
            .method("GET")
            .uri("/api/v1/holdings/acme/finance/bank?chart=chart")
            .header("host", "acme.example.test")
            .header("cookie", cookie)
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "finance-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::empty())
            .unwrap();
        let response = runtime.router().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        runtime.close().await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(value["data"]["statements"].is_array());
    })
    .await;
}

#[tokio::test]
async fn projects_cost_sources_use_signed_composition_and_live_postgres_rows() {
    use erpx_platform_composition::{
        finance_journal_detail_http::FinanceJournalReadScopeHeaders,
        projects::{ProjectsBackend, ProjectsConfiguration, ProjectsService},
    };
    use erpx_projects_server::public::project_actuals_http::{
        ProjectActualsHttpTarget, project_actuals_router,
    };

    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        let pool = &p.system.holdings[0];
        sqlx::raw_sql(
            r#"
            INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
            VALUES('*','custom_finance_review',2,'["finance.read","finance.write","finance.approve","module.finance.read","records.read","module.projects.read"]',
                   '[]','["holding","branch","department"]','synthetic-fixture',0);
            UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';
            UPDATE assignments SET modules_json='["finance","projects"]'
            WHERE id IN ('finance-fixture-a','finance-fixture-b');
            INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at)
            VALUES('cost-person','fixture-a','company','Synthetic Projects staff','TH','fixture-a',0,0);
            INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)
            VALUES('cost-engagement','cost-person','company','employee','salaried','active','2026-01-01','Synthetic Projects staff','THB','fixture-a',0,0);
            INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version)
            VALUES('company','fixture-a','local:fixture-a','cost-person','active','local',1);
            INSERT INTO staff_projects(id,company_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status) VALUES
            ('cost-project','company','Visible Project','Synthetic fixture','fixture-a',1,0,0,'active'),
            ('other-project','company','Hidden Project','Synthetic fixture','fixture-b',1,0,0,'active');
            INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,created_at,updated_at)
            VALUES('project-expense','company','chart','510','Project expense','expense','THB',0,0);
            INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,posted_by,posted_at,created_at,updated_at)
            VALUES('project-expense-journal','company','chart','period','J-PROJECT-COST','2026-01-01','THB','posted','fixture-a','fixture-b',0,0,0);
            INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,ordinal) VALUES
            ('project-expense-line','project-expense-journal','project-expense',7501,0,0),
            ('project-credit-line','project-expense-journal','cash',0,7501,1);
            INSERT INTO staff_project_cost_allocations(id,company_id,project_id,journal_line_id,amount_minor,state,version,created_by,approved_by,created_at,updated_at)
            VALUES('allocated-project-cost','company','cost-project','project-expense-line',5001,'approved',1,'fixture-a','fixture-b',0,0);
            "#,
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let service = Arc::new(ProjectsService::new(
            p.authorizer.clone(),
            ProjectsConfiguration::new(
                HoldingId::new("h001").unwrap(),
                CompanyId::new("company").unwrap(),
            ),
            p.system.scenario.clock.clone(),
            Arc::new(current_package_catalogue().unwrap()),
            pool.clone(),
        ));
        let router = project_actuals_router(vec![ProjectActualsHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(ProjectsBackend::new(
                Arc::new(review::account::fixture::account::policy()),
                Arc::new(FinanceJournalReadScopeHeaders),
                service,
            )),
        }])
        .unwrap();
        let send = |request| {
            let router = router.clone();
            async move {
                tokio::time::timeout(std::time::Duration::from_secs(8), router.oneshot(request))
                    .await
                    .expect("signed Projects request exceeded its test deadline")
                    .unwrap()
            }
        };
        let cookie = format!("__Host-erpx-product={}", p.maker_token.expose());
        let make_request = |project: &str, credential: Option<&str>, origin: &str, rev: &str| {
            let request = Request::builder()
                .method("GET")
                .uri(format!("/api/v1/holdings/acme/projects/{project}/cost-sources"))
                .header("host", "acme.example.test")
                .header("origin", origin)
                .header("x-erpx-context-company", "company")
                .header("x-erpx-context-assignment", "finance-fixture-a")
                .header("x-erpx-context-revision", rev)
                .header("x-erpx-context-assignment-version", "3");
            let request = if let Some(credential) = credential {
                request.header("cookie", credential)
            } else {
                request
            };
            request.body(Body::empty()).unwrap()
        };
        let origin = "https://acme.example.test";
        let request = || make_request("cost-project", Some(&cookie), origin, "7");
        let denied = send(request()).await;
        let denied_status = denied.status();
        let denied_body = to_bytes(denied.into_body(), 1024 * 1024).await.unwrap();
        assert_eq!(denied_status, StatusCode::FORBIDDEN, "{}", String::from_utf8_lossy(&denied_body));
        let denied_reply: serde_json::Value = serde_json::from_slice(&denied_body).unwrap();
        assert_eq!(denied_reply["error"]["code"], "PACKAGE_REQUIRED");

        let now = erpx_platform_shared_server::public::Clock::now(p.system.scenario.clock.as_ref()).get();
        let mut transaction = pool.raw().begin().await.unwrap();
        for package_id in ["projects", "projects-costs"] {
            sqlx::query(
                "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
                 VALUES('company',$1,1,'active',0,$2,1,'Synthetic Projects purchase','public synthetic evidence',$3)",
            )
            .bind(package_id)
            .bind(now + 3_600_000)
            .bind(now)
            .execute(&mut *transaction)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
                 SELECT 'project-get-'||package_id,'company',package_id,'fixture-a','synthetic-request',NULL, \
                 jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$2 \
                 FROM company_package_grants WHERE company_id='company' AND package_id=$1",
            )
            .bind(package_id)
            .bind(now)
            .execute(&mut *transaction)
            .await
            .unwrap();
        }
        transaction.commit().await.unwrap();

        let response = send(request()).await;
        let status = response.status();
        let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        let reply: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(reply["data"].as_array().unwrap().len(), 1);
        assert_eq!(reply["data"][0]["source_line_id"], "project-expense-line");
        assert_eq!(reply["data"][0]["debit_minor"], "7501");
        assert_eq!(reply["data"][0]["remaining_minor"], "2500");
        assert_eq!(reply["data"][0]["debit"], "75.01");
        assert_eq!(reply["data"][0]["remaining"], "25.00");
        assert_eq!(reply["context"]["assignmentId"], "finance-fixture-a");
        assert_eq!(reply["context"]["assignmentVersion"], 3);
        assert_eq!(reply["context"]["revision"], 7);

        for (project, credential, request_origin, revision, expected) in [
            ("cost-project", None, origin, "7", StatusCode::UNAUTHORIZED),
            ("cost-project", Some(cookie.as_str()), origin, "6", StatusCode::CONFLICT),
            ("cost-project", Some(cookie.as_str()), "https://northstar.example.test", "7", StatusCode::FORBIDDEN),
            ("other-project", Some(cookie.as_str()), origin, "7", StatusCode::NOT_FOUND),
        ] {
            let response = send(make_request(project, credential, request_origin, revision)).await;
            let status = response.status();
            let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
            assert_eq!(status, expected, "{}", String::from_utf8_lossy(&body));
        }

        sqlx::query(
            "INSERT INTO staff_projects(id,company_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status) \
             VALUES('review-project','company','Reviewed Project','Synthetic fixture','fixture-a',1,0,0,'active')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO staff_project_cost_allocations(id,company_id,project_id,journal_line_id,             amount_minor,state,version,created_by,created_at,updated_at)              VALUES('review-by-allocation','company','review-project','project-expense-line',1250,'draft',1,'fixture-b',0,0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let make_decision = |path| {
            Request::builder()
                .method("POST")
                .uri(path)
                .header("host", "acme.example.test")
                .header("origin", origin)
                .header("cookie", &cookie)
                .header("idempotency-key", "project-allocation-review-by-id")
                .header("content-type", "application/json")
                .header("x-erpx-context-company", "company")
                .header("x-erpx-context-assignment", "finance-fixture-a")
                .header("x-erpx-context-revision", "7")
                .header("x-erpx-context-assignment-version", "3")
                .body(Body::from(r#"{"action":"approve","expectedVersion":1,"reason":"Reviewed expense allocation."}"#))
                .unwrap()
        };
        for path in [
            "/api/v1/holdings/acme/projects/cost-allocations/review-by-allocation/decision",
            "/api/v1/holdings/acme/projects/review-project/cost-allocations/review-by-allocation/decision",
        ] {
            let response = send(make_decision(path)).await;
            let status = response.status();
            let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
            assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
            let reply: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(
                reply["data"],
                serde_json::json!({"id":"review-by-allocation","version":2,"state":"approved"}),
            );
        }
        let stored: (String, String, i64, Option<String>) = sqlx::query_as(
            "SELECT project_id,state,version,approved_by FROM staff_project_cost_allocations              WHERE company_id='company' AND id='review-by-allocation'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(stored, ("review-project".into(), "approved".into(), 2, Some("fixture-a".into())));
    })
    .await;
}

#[tokio::test]
async fn bank_workspace_two_companies_use_authenticated_selected_context() {
    review::account::with_system(|system| async move {
        let p=review::setup_with_finance(system,true).await;seed(&p).await;
        let db=p.system.holdings[0].raw();
        sqlx::raw_sql("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active'); INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('finance-foreign-b','fixture-b','custom_finance_review','[\"finance\"]','foreign',0,9000000000000,3,'holding'); UPDATE active_work_contexts SET company_id='foreign',assignment_id='finance-foreign-b',assignment_version=3,revision=7 WHERE user_id='fixture-b'").execute(db).await.unwrap();
        let mut tx=db.begin().await.unwrap();
        sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) SELECT 'foreign',package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at FROM company_package_grants WHERE company_id='company' AND package_id='finance'").execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'foreign-finance-grant',company_id,package_id,'fixture-b','foreign-fixture',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),updated_at FROM company_package_grants WHERE company_id='foreign' AND package_id='finance'").execute(&mut *tx).await.unwrap();tx.commit().await.unwrap();
        let app=router_for(&p,true);
        let make=|token:Option<&str>,company:&str,assignment:&str,revision:&str|{let mut b=Request::builder().method("GET").uri("/api/v1/holdings/acme/finance/bank").header("host","acme.example.test").header("origin","https://acme.example.test").header("x-erpx-context-company",company).header("x-erpx-context-assignment",assignment).header("x-erpx-context-revision",revision).header("x-erpx-context-assignment-version","3");if let Some(t)=token{b=b.header("cookie",format!("__Host-erpx-product={t}"));}b.body(Body::empty()).unwrap()};
        let a=p.maker_token.expose();let b=p.reviewer_token.expose();
        for (token,company,assignment,statement) in [(a,"company","finance-fixture-a","stmt-035"),(b,"foreign","finance-foreign-b","foreign-stmt")] {let response=app.clone().oneshot(make(Some(token),company,assignment,"7")).await.unwrap();let status=response.status();let bytes=to_bytes(response.into_body(),1024*1024).await.unwrap();assert_eq!(status,StatusCode::OK,"{}",String::from_utf8_lossy(&bytes));let value:serde_json::Value=serde_json::from_slice(&bytes).unwrap();let rows=value["data"]["statements"].as_array().unwrap();assert!(rows.iter().any(|r|r["id"]==statement));assert!(rows.iter().all(|r|r["company_id"]==company));}
        let mut missing=make(Some(a),"company","finance-fixture-a","7");missing.headers_mut().remove("x-erpx-context-company");
        let mut duplicate=make(Some(a),"company","finance-fixture-a","7");duplicate.headers_mut().append("x-erpx-context-company","foreign".parse().unwrap());
        for (label,request,expected,code) in [("unauthenticated",make(None,"unknown","finance-fixture-a","7"),StatusCode::UNAUTHORIZED,"UNAUTHENTICATED"),("foreign selection without actor role",make(Some(a),"foreign","finance-fixture-a","7"),StatusCode::CONFLICT,"WORK_ROLE_REQUIRED"),("stale revision",make(Some(a),"company","finance-fixture-a","6"),StatusCode::CONFLICT,"WORK_CONTEXT_CHANGED"),("missing selection",missing,StatusCode::CONFLICT,"WORK_COMPANY_REQUIRED"),("duplicate selection",duplicate,StatusCode::UNPROCESSABLE_ENTITY,"AMBIGUOUS_REQUEST_AUTHORITY")] {let response=app.clone().oneshot(request).await.unwrap();let status=response.status();let body=to_bytes(response.into_body(),65536).await.unwrap();let v:serde_json::Value=serde_json::from_slice(&body).unwrap();assert_eq!(status,expected,"{label}: {v}");assert_eq!(v["error"]["code"],code,"{label}: {v}");}
    }).await;
}
