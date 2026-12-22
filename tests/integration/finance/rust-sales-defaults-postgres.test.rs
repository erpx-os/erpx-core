//! Actual native Finance sales-defaults workspace, prepare and independent
//! decision over leased PostgreSQL and the caller's command receipts.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod facts;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_commerce_server::public::order_http::{
    CommerceOrderHttpTarget, commerce_order_http_router,
};
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_finance_server::public::sales_defaults::{
    SalesDefaultsDecisionInput, SalesDefaultsPrepareInput,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_platform_composition::commerce::{
    CommerceBackend, CommerceConfiguration, CommerceService,
};
use erpx_platform_composition::commerce_sales_service_products::commerce_sales_service_products_composed_router;
use erpx_platform_composition::finance_journal_detail::*;
use erpx_platform_composition::finance_journal_detail_http::*;
use erpx_platform_composition::finance_journal_review::FinanceJournalEnvironment;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{CommandKey, CompanyId, HoldingId};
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

fn maker(p: &Prepared) -> HoldingWorkspaceRequest {
    p.maker_selection.clone()
}

fn reviewer(p: &Prepared) -> HoldingWorkspaceRequest {
    p.reviewer_selection.clone()
}

fn owned_maker(
    p: &Prepared,
) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, erpx_platform_shared_server::public::BusinessError>
+ Send
+ 'static {
    let request = maker(p);
    move || Ok(request)
}

fn owned_reviewer(
    p: &Prepared,
) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, erpx_platform_shared_server::public::BusinessError>
+ Send
+ 'static {
    let request = reviewer(p);
    move || Ok(request)
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES\
         ('ar','company','chart','1100','Trade receivables','asset','THB',1,'receivable','active',1,0,0),\
         ('vat','company','chart','2200','Output VAT','liability','THB',0,'none','active',1,0,0) ON CONFLICT DO NOTHING;\
         UPDATE finance_accounts SET currency='THB' WHERE company_id='company' AND id='sales';\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES\
         ('defaults-customer','company','customer','DEF-C','Defaults customer','THB','active',1,0,0) ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn prepare_input() -> SalesDefaultsPrepareInput {
    SalesDefaultsPrepareInput {
        chart_id: "chart".into(),
        currency: "THB".into(),
        receivable_account_id: "ar".into(),
        revenue_account_id: "sales".into(),
        tax_account_id: Some("vat".into()),
        reason: "Approved sales accounts for native defaults".into(),
    }
}

fn decision(action: &str, version: i64) -> SalesDefaultsDecisionInput {
    SalesDefaultsDecisionInput {
        expected_version: version,
        action: action.into(),
        reason: "Independent review of the native sales accounts".into(),
    }
}

#[tokio::test]
async fn sales_defaults_prepare_and_independent_approval() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let workspace = service(&p)
            .sales_defaults_workspace("acme.example.test", p.maker.clone(), owned_maker(&p))
            .await
            .unwrap();
        assert!(!workspace.data.options.charts.is_empty());
        assert!(workspace
            .data
            .options
            .accounts
            .iter()
            .any(|row| row["id"] == "ar"));
        assert!(workspace
            .data
            .options
            .parties
            .iter()
            .any(|row| row["id"] == "defaults-customer"));
        assert!(workspace.data.editions.is_empty());
        assert!(workspace.data.usable_defaults.is_empty());

        let key = "sales-defaults-0001";
        let prepared = service(&p)
            .prepare_sales_defaults(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new(key).unwrap(),
                prepare_input(),
            )
            .await
            .unwrap();
        assert_eq!(prepared.data.id, format!("sales-defaults-{key}"));
        assert_eq!(prepared.data.status, "draft");
        assert_eq!(prepared.data.version, 1);

        let replay = service(&p)
            .prepare_sales_defaults(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new(key).unwrap(),
                prepare_input(),
            )
            .await
            .unwrap();
        assert_eq!(replay.data.id, prepared.data.id);
        let drafts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_sales_defaults WHERE company_id='company' AND status='draft'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(drafts, 1);

        // The creator cannot approve their own edition.
        match service(&p)
            .decide_sales_defaults(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("sales-defaults-self-0001").unwrap(),
                prepared.data.id.clone(),
                decision("approve", 1),
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "INDEPENDENT_APPROVER_REQUIRED");
            }
            other => panic!("self approval must fail: {other:?}"),
        }

        let approved = service(&p)
            .decide_sales_defaults(
                "acme.example.test",
                p.reviewer.clone(),
                owned_reviewer(&p),
                CommandKey::new("sales-defaults-approve-0001").unwrap(),
                prepared.data.id.clone(),
                decision("approve", 1),
            )
            .await
            .unwrap();
        assert_eq!(approved.data.status, "approved");
        assert_eq!(approved.data.version, 2);

        let after = service(&p)
            .sales_defaults_workspace("acme.example.test", p.maker.clone(), owned_maker(&p))
            .await
            .unwrap();
        assert_eq!(after.data.usable_defaults, vec![prepared.data.id.clone()]);
        assert!(after.data.issues.is_empty());
        let edition = after
            .data
            .editions
            .iter()
            .find(|row| row["id"] == prepared.data.id.as_str())
            .unwrap();
        assert_eq!(edition["status"], "approved");
        assert_eq!(edition["reviewed_by"], "fixture-b");

        // A newer approved edition supersedes the previous one for the currency.
        let second = service(&p)
            .prepare_sales_defaults(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("sales-defaults-0002").unwrap(),
                prepare_input(),
            )
            .await
            .unwrap();
        service(&p)
            .decide_sales_defaults(
                "acme.example.test",
                p.reviewer.clone(),
                owned_reviewer(&p),
                CommandKey::new("sales-defaults-approve-0002").unwrap(),
                second.data.id.clone(),
                decision("approve", 1),
            )
            .await
            .unwrap();
        let final_state = service(&p)
            .sales_defaults_workspace("acme.example.test", p.maker.clone(), owned_maker(&p))
            .await
            .unwrap();
        assert_eq!(final_state.data.usable_defaults, vec![second.data.id.clone()]);
        let old = final_state
            .data
            .editions
            .iter()
            .find(|row| row["id"] == prepared.data.id.as_str())
            .unwrap();
        assert_eq!(old["status"], "superseded");

        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE operation IN ('finance.sales-defaults.prepare','finance.sales-defaults.decide') AND actor_id IN ('fixture-a','fixture-b')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 4);
    })
    .await;
}

#[tokio::test]
async fn sales_defaults_reject_branch_scope_duplicate_accounts_and_stale_version() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        seed(&p.system.holdings[0]).await;
        let mut branch = maker(&p);
        branch.branch_slug = Some("branch".into());
        match service(&p)
            .prepare_sales_defaults(
                "acme.example.test",
                p.maker.clone(),
                move || Ok(branch.clone()),
                CommandKey::new("sales-defaults-scope-0001").unwrap(),
                prepare_input(),
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => {
                assert!(matches!(
                    error.kind,
                    erpx_platform_shared_server::public::FailureKind::Conflict
                        | erpx_platform_shared_server::public::FailureKind::Forbidden
                        | erpx_platform_shared_server::public::FailureKind::NotFound
                ));
            }
            other => panic!("branch scope must fail: {other:?}"),
        }
        let mut duplicate = prepare_input();
        duplicate.revenue_account_id = "ar".into();
        match service(&p)
            .prepare_sales_defaults(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("sales-defaults-duplicate-0001").unwrap(),
                duplicate,
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => {
                assert_eq!(error.code, "SALES_ACCOUNTS_INVALID");
            }
            other => panic!("duplicate accounts must fail: {other:?}"),
        }
        let prepared = service(&p)
            .prepare_sales_defaults(
                "acme.example.test",
                p.maker.clone(),
                owned_maker(&p),
                CommandKey::new("sales-defaults-stale-0001").unwrap(),
                prepare_input(),
            )
            .await
            .unwrap();
        match service(&p)
            .decide_sales_defaults(
                "acme.example.test",
                p.reviewer.clone(),
                owned_reviewer(&p),
                CommandKey::new("sales-defaults-stale-0002").unwrap(),
                prepared.data.id,
                decision("approve", 9),
            )
            .await
        {
            Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                error,
            )) => {
                assert_eq!(error.code, "VERSION_CONFLICT");
            }
            other => panic!("stale version must fail: {other:?}"),
        }
    })
    .await;
}

#[tokio::test]
async fn sales_defaults_http_routes_accept_real_session_and_command_key() {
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
        let read = Request::builder()
            .method("GET")
            .uri("/api/v1/holdings/acme/finance/sales/defaults")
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
        let response = app.clone().oneshot(read).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(
            !value["data"]["options"]["charts"]
                .as_array()
                .unwrap()
                .is_empty()
        );

        let key = "sales-defaults-http-0001";
        let prepare = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/finance/sales/defaults")
            .header("host", "acme.example.test")
            .header(
                "cookie",
                format!("__Host-erpx-product={}", p.maker_token.expose()),
            )
            .header("origin", "https://acme.example.test")
            .header("content-type", "application/json")
            .header("idempotency-key", key)
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "finance-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::from(serde_json::to_vec(&prepare_input()).unwrap()))
            .unwrap();
        let response = app.clone().oneshot(prepare).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status, StatusCode::CREATED, "{value}");
        assert_eq!(value["data"]["id"], format!("sales-defaults-{key}"));
        assert_eq!(value["data"]["status"], "draft");

        let decide = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/v1/holdings/acme/finance/sales/defaults/{}/decide",
                value["data"]["id"].as_str().unwrap()
            ))
            .header("host", "acme.example.test")
            .header(
                "cookie",
                format!("__Host-erpx-product={}", p.reviewer_token.expose()),
            )
            .header("origin", "https://acme.example.test")
            .header("content-type", "application/json")
            .header("idempotency-key", "sales-defaults-http-0002")
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "finance-fixture-b")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::from(
                serde_json::to_vec(&decision("approve", 1)).unwrap(),
            ))
            .unwrap();
        let response = app.oneshot(decide).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    })
    .await;
}

#[tokio::test]
async fn sales_defaults_approval_populates_editor_options_and_new_order() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        sqlx::raw_sql(
            "INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version,tracking_mode,item_type)VALUES('defaults-product','company','DEF-P','Defaults product','each',10000,700,'active',1,'none','service');\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,status,created_at,updated_at)VALUES('d01-pay','chart','company','AC-2','Account 2','liability','THB','active',0,0),('d01-inv','chart','company','AC-4','Account 4','asset','THB','active',0,0),('d01-clr','chart','company','AC-5','Account 5','liability','THB','active',0,0),('d01-cogs','chart','company','AC-6','Account 6','expense','THB','active',0,0),('d01-in','chart','company','AC-7','Account 7','asset','THB','active',0,0),('d01-cash','chart','company','AC-9','Account 9','asset','THB','active',0,0);\
             INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id)VALUES('company','chart','THB','ar','d01-pay','sales','d01-inv','d01-clr','d01-cogs','d01-in','vat','d01-cash');\
             INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note)VALUES('d01-fx','company','THB','2026-11-10',40,'fixture-b',1000,'Sales 01 order quote');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_finance_review',2,'[\"finance.read\",\"finance.write\",\"finance.approve\",\"module.finance.read\",\"commerce.read\",\"commerce.sales\",\"commerce.approve\",\"module.sales.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';\
             UPDATE assignments SET modules_json='[\"finance\",\"sales\"]',version=4 WHERE id='finance-fixture-a';\
             UPDATE active_work_contexts SET assignment_version=4 WHERE assignment_id='finance-fixture-a';\
             INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)VALUES('company','sales',1,'active',0,9000000000000,1,'Synthetic reviewed sales purchase','public synthetic evidence',0);\
             INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)SELECT 'defaults-sales-origin-grant','company','sales','fixture-a','synthetic-sales-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 FROM company_package_grants WHERE company_id='company' AND package_id='sales';",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let finance_app = finance_journal_read_router(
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
        let commerce_config = CommerceConfiguration::for_companies(
            HoldingId::new("h001").unwrap(),
            vec![CompanyId::new("company").unwrap()],
        )
        .unwrap();
        let commerce_service = CommerceService::new(
            p.authorizer.clone(),
            commerce_config,
            p.system.scenario.clock.clone(),
        );
        let commerce_backend = CommerceBackend::new(
            Arc::new(account::fixture::account::policy()),
            Arc::new(FinanceJournalReadScopeHeaders),
            Arc::new(commerce_service),
        );
        let commerce_app = commerce_order_http_router(vec![CommerceOrderHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(commerce_backend),
        }])
        .unwrap();
        let maker_cookie = format!("__Host-erpx-product={}", p.maker_token.expose());
        let reviewer_cookie = format!("__Host-erpx-product={}", p.reviewer_token.expose());
        let context = |b: axum::http::request::Builder,
                       cookie: &str,
                       assignment: &str,
                       version: &str| {
            b.header("host", "acme.example.test")
                .header("origin", "https://acme.example.test")
                .header("cookie", cookie)
                .header("x-erpx-context-company", "company")
                .header("x-erpx-context-assignment", assignment)
                .header("x-erpx-context-revision", "7")
                .header("x-erpx-context-assignment-version", version)
        };
        let editor_request = |cookie: &str, assignment: &str, version: &str| {
            context(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/holdings/acme/commerce/editor-options"),
                cookie,
                assignment,
                version,
            )
            .body(Body::empty())
            .unwrap()
        };
        let (status, body) = {
            let response = commerce_app
                .clone()
                .oneshot(editor_request(&maker_cookie, "finance-fixture-a", "4"))
                .await
                .unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
            (status, serde_json::from_slice::<serde_json::Value>(&bytes).unwrap())
        };
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"]["code"], "COMMERCE_SETUP_REQUIRED");
        let prepare = context(
            Request::builder()
                .method("POST")
                .uri("/api/v1/holdings/acme/finance/sales/defaults")
                .header("content-type", "application/json")
                .header("idempotency-key", "sales01-prepare-0001"),
            &maker_cookie,
            "finance-fixture-a",
            "4",
        )
        .body(Body::from(serde_json::to_vec(&prepare_input()).unwrap()))
        .unwrap();
        let (status, prepared) = {
            let response = finance_app.clone().oneshot(prepare).await.unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
            (status, serde_json::from_slice::<serde_json::Value>(&bytes).unwrap())
        };
        assert_eq!(status, StatusCode::CREATED, "{prepared}");
        assert_eq!(prepared["data"]["id"], "sales-defaults-sales01-prepare-0001");
        assert_eq!(prepared["data"]["status"], "draft");
        let decide = context(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/holdings/acme/finance/sales/defaults/{}/decide",
                    prepared["data"]["id"].as_str().unwrap()
                ))
                .header("content-type", "application/json")
                .header("idempotency-key", "sales01-approve-0001"),
            &reviewer_cookie,
            "finance-fixture-b",
            "3",
        )
        .body(Body::from(
            serde_json::to_vec(&decision("approve", 1)).unwrap(),
        ))
        .unwrap();
        let (status, approved) = {
            let response = finance_app.oneshot(decide).await.unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
            (status, serde_json::from_slice::<serde_json::Value>(&bytes).unwrap())
        };
        assert_eq!(status, StatusCode::OK, "{approved}");
        assert_eq!(approved["data"]["status"], "approved");
        assert_eq!(approved["data"]["version"], 2);
        let (status, options) = {
            let response = commerce_app
                .clone()
                .oneshot(editor_request(&maker_cookie, "finance-fixture-a", "4"))
                .await
                .unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
            (status, serde_json::from_slice::<serde_json::Value>(&bytes).unwrap())
        };
        assert_eq!(status, StatusCode::OK, "{options}");
        assert_eq!(options["data"]["currency"], "THB");
        assert!(options["data"]["parties"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == "defaults-customer"));
        assert!(options["data"]["products"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == "defaults-product"));
        let order_body = serde_json::json!({"kind":"sales","partyId":"defaults-customer","orderDate":"2026-11-10","dueDate":"2026-11-15","note":"Sales 01 defaults proof","lines":[{"productId":"defaults-product","quantity":"1","price":"100","taxBps":700}]})
            .to_string();
        let order_request = |body: &str| {
            context(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/holdings/acme/commerce/orders")
                    .header("content-type", "application/json")
                    .header("idempotency-key", "sales01-order-0001"),
                &maker_cookie,
                "finance-fixture-a",
                "4",
            )
            .body(Body::from(body.to_owned()))
            .unwrap()
        };
        let mut created = None;
        for _ in 0..2 {
            let response = commerce_app
                .clone()
                .oneshot(order_request(&order_body))
                .await
                .unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
            let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(status, StatusCode::OK, "{value}");
            assert_eq!(value["data"]["id"], "order-sales01-order-0001");
            assert_eq!(value["data"]["version"], 1);
            match &created {
                None => created = Some(value),
                Some(first) => assert_eq!(&value, first),
            }
        }
        let orders: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM commerce_orders WHERE id='order-sales01-order-0001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(orders, 1);
        let lines: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM commerce_order_lines WHERE order_id='order-sales01-order-0001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(lines, 1);
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id='sales01-order-0001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 1);
        let defaults_status: String = sqlx::query_scalar(
            "SELECT status FROM finance_sales_defaults WHERE id='sales-defaults-sales01-prepare-0001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(defaults_status, "approved");
        let detail = context(
            Request::builder().method("GET").uri(
                "/api/v1/holdings/acme/commerce/orders/order-sales01-order-0001",
            ),
            &maker_cookie,
            "finance-fixture-a",
            "4",
        )
        .body(Body::empty())
        .unwrap();
        let response = commerce_app.oneshot(detail).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["data"]["order"]["id"], "order-sales01-order-0001");
        assert_eq!(value["data"]["order"]["party_id"], "defaults-customer");
        assert_eq!(value["data"]["order"]["kind"], "sales");
    })
    .await;
}

#[tokio::test]
async fn sales_service_product_create_list_replay_once_with_real_grant() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        sqlx::raw_sql(
            "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,status,created_at,updated_at)VALUES('svc03-pay','chart','company','AC-2','Account 2','liability','THB','active',0,0),('svc03-inv','chart','company','AC-4','Account 4','asset','THB','active',0,0),('svc03-clr','chart','company','AC-5','Account 5','liability','THB','active',0,0),('svc03-cogs','chart','company','AC-6','Account 6','expense','THB','active',0,0),('svc03-in','chart','company','AC-7','Account 7','asset','THB','active',0,0),('svc03-cash','chart','company','AC-9','Account 9','asset','THB','active',0,0);\
             INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id)VALUES('company','chart','THB','ar','svc03-pay','sales','svc03-inv','svc03-clr','svc03-cogs','svc03-in','vat','svc03-cash');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_finance_review',2,'[\"finance.read\",\"finance.write\",\"finance.approve\",\"module.finance.read\",\"commerce.read\",\"commerce.sales\",\"commerce.approve\",\"module.sales.read\",\"inventory.prepare\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';\
             UPDATE assignments SET modules_json='[\"finance\",\"sales\",\"inventory\"]',version=4 WHERE id='finance-fixture-a';\
             UPDATE active_work_contexts SET assignment_version=4 WHERE assignment_id='finance-fixture-a';\
             INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)VALUES('company','sales',1,'active',0,9000000000000,1,'Synthetic reviewed sales purchase','public synthetic evidence',0);\
             INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)SELECT 'svc03-sales-origin-grant','company','sales','fixture-a','synthetic-sales-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 FROM company_package_grants WHERE company_id='company' AND package_id='sales';",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let app = commerce_sales_service_products_composed_router(
            "acme.example.test",
            "acme",
            "https://acme.example.test",
            pool.clone(),
            p.authorizer.clone(),
            Arc::new(account::fixture::account::policy()),
            HoldingId::new("h001").unwrap(),
        )
        .unwrap();
        let maker_cookie = format!("__Host-erpx-product={}", p.maker_token.expose());
        let context = |b: axum::http::request::Builder| {
            b.header("host", "acme.example.test")
                .header("origin", "https://acme.example.test")
                .header("cookie", maker_cookie.as_str())
                .header("x-erpx-context-company", "company")
                .header("x-erpx-context-assignment", "finance-fixture-a")
                .header("x-erpx-context-revision", "7")
                .header("x-erpx-context-assignment-version", "4")
        };
        let body = r#"{"itemType":"service","trackingMode":"none","sku":"SVC-03","name":"Sales 03 service","unit":"each","price":"12.50","taxBps":700,"status":"active"}"#;
        let create_request = || {
            context(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/holdings/acme/commerce/sales-service-products")
                    .header("content-type", "application/json")
                    .header("idempotency-key", "svc03-create-0001"),
            )
            .body(Body::from(body))
            .unwrap()
        };
        let (status, created) = {
            let response = app.clone().oneshot(create_request()).await.unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
            (status, serde_json::from_slice::<serde_json::Value>(&bytes).unwrap())
        };
        assert_eq!(status, StatusCode::CREATED, "{created}");
        assert_eq!(
            created,
            serde_json::json!({"data":{"id":"products-svc03-create-0001","version":1}})
        );
        let list = context(
            Request::builder()
                .method("GET")
                .uri("/api/v1/holdings/acme/commerce/sales-service-products"),
        )
        .body(Body::empty())
        .unwrap();
        let (status, view) = {
            let response = app.clone().oneshot(list).await.unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
            (status, serde_json::from_slice::<serde_json::Value>(&bytes).unwrap())
        };
        assert_eq!(status, StatusCode::OK, "{view}");
        assert_eq!(view["data"]["available"], true);
        assert_eq!(view["data"]["canCreate"], true);
        let products = view["data"]["products"].as_array().unwrap();
        assert_eq!(products.len(), 1, "{view}");
        assert_eq!(products[0]["id"], "products-svc03-create-0001");
        assert_eq!(products[0]["sku"], "SVC-03");
        assert_eq!(products[0]["name"], "Sales 03 service");
        assert_eq!(products[0]["priceMinor"], 1250);
        assert_eq!(products[0]["taxBps"], 700);
        assert_eq!(products[0]["status"], "active");
        assert_eq!(products[0]["version"], 1);
        let (status, replayed) = {
            let response = app.oneshot(create_request()).await.unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
            (status, serde_json::from_slice::<serde_json::Value>(&bytes).unwrap())
        };
        assert_eq!(status, StatusCode::CREATED, "{replayed}");
        assert_eq!(replayed, created);
        let products_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM commerce_products WHERE company_id='company' AND id='products-svc03-create-0001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(products_count, 1);
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id='svc03-create-0001' AND operation='commerce.products.create'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 1);
    })
    .await;
}
