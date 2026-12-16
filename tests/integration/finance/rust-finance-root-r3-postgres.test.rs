//! Finance root admission against leased PostgreSQL and a real synthetic SSO session.
//! These tests do not claim gateway or TypeScript-oracle parity.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_identity_access_server::public::account_holding_bindings::{
    ConfiguredAccountHolding, ConfiguredHoldingRegistry,
};
use erpx_platform_composition::{
    finance_journal_detail_http::FinanceJournalReadScopeHeaders,
    finance_root_r3::{
        FinanceRootConfiguration, FinanceRootService, FinanceRootTarget, finance_root_router,
    },
};
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use std::sync::Arc;
use tower::ServiceExt;

fn router(p: &review::Prepared, mode: PackageEnforcementMode) -> axum::Router {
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
    let config = FinanceRootConfiguration::new(
        HoldingId::new("h001").unwrap(),
        CompanyId::new("company").unwrap(),
        Arc::new(current_package_catalogue().unwrap()),
        mode,
    )
    .unwrap();
    finance_root_router(
        Arc::new(policy),
        Arc::new(registry),
        Arc::new(FinanceJournalReadScopeHeaders),
        vec![FinanceRootTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            service: Arc::new(FinanceRootService::new(
                p.authorizer.clone(),
                config,
                p.system.scenario.clock.clone(),
            )),
        }],
    )
    .unwrap()
}

fn get(path: &str, cookie: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(path)
        .header("host", "acme.example.test")
        .header("origin", "https://acme.example.test")
        .header("cookie", cookie)
        .header("x-erpx-context-company", "company")
        .header("x-erpx-context-assignment", "finance-fixture-a")
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", "3")
        .body(Body::empty())
        .unwrap()
}

async fn body(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn finance_root_requires_session_and_retains_chart_query_contract() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        sqlx::query("UPDATE finance_charts SET name='Operations ledger' WHERE id='chart'")
            .execute(p.system.holdings[0].raw())
            .await
            .unwrap();
        p.create("root-journal-1", false).await.unwrap();
        p.review("journal-root-journal-1", "root-post-1", review::post()).await.unwrap();
        let app = router(&p, PackageEnforcementMode::Enforced);
        let cookie = format!("__Host-erpx-product={}", p.maker_token.expose());
        let response = app
            .clone()
            .oneshot(get("/api/v1/holdings/acme/finance", ""))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let response = app
            .clone()
            .oneshot(get("/api/v1/holdings/acme/finance", &cookie))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get("cache-control").unwrap(),
            "private, no-store"
        );
        let data = body(response).await;
        assert_eq!(data["data"]["charts"].as_array().unwrap().len(), 2);
        assert!(
            data["data"]["journals"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "journal-root-journal-1")
        );
        assert!(data["data"]["invoices"].is_array());
        assert!(data["data"]["payments"].is_array());
        assert_eq!(data["data"]["report"]["dates"], serde_json::json!({}));
        assert_eq!(data["data"]["report"]["trialBalance"], serde_json::json!([
            {"id":"cash","code":"100","name":"Cash","category":"asset","debit":"100.00","credit":"0.00","balance":"100.00"},
            {"id":"sales","code":"400","name":"Sales","category":"revenue","debit":"0.00","credit":"100.00","balance":"-100.00"}
        ]));
        let response = app
            .clone()
            .oneshot(get("/api/v1/holdings/acme/finance?chartId=", &cookie))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body(response).await["error"]["code"], "CHART_REQUIRED");
        let response = app
            .clone()
            .oneshot(get("/api/v1/holdings/acme/finance?chartId=missing%2Fchart", &cookie))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(body(response).await["error"]["code"], "CHART_NOT_FOUND");
        let response = app
            .clone()
            .oneshot(get(
                "/api/v1/holdings/acme/finance?chartId=book-chart&chartId=missing",
                &cookie,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            body(response).await["data"]["journals"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "journal-root-journal-1"),
            "report chart must not change the journal's independently selected ledger"
        );
        let mut stale = get("/api/v1/holdings/acme/finance", &cookie);
        stale
            .headers_mut()
            .insert("x-erpx-context-revision", "8".parse().unwrap());
        assert_ne!(
            app.clone().oneshot(stale).await.unwrap().status(),
            StatusCode::OK
        );
        let mut foreign = get("/api/v1/holdings/acme/finance", &cookie);
        foreign
            .headers_mut()
            .insert("x-erpx-context-company", "foreign".parse().unwrap());
        assert_ne!(
            app.clone().oneshot(foreign).await.unwrap().status(),
            StatusCode::OK
        );
        sqlx::query("UPDATE assignments SET revoked_at=1 WHERE id='finance-fixture-a'")
            .execute(p.system.holdings[0].raw())
            .await
            .unwrap();
        assert_ne!(
            app.oneshot(get("/api/v1/holdings/acme/finance", &cookie))
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
    })
    .await;
}

#[tokio::test]
async fn journal_accounting_purchase_is_required_in_every_rollout_mode() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let cookie = format!("__Host-erpx-product={}", p.maker_token.expose());
        for mode in [
            PackageEnforcementMode::Disabled,
            PackageEnforcementMode::Shadow,
            PackageEnforcementMode::Enforced,
        ] {
            let response = router(&p, mode)
                .oneshot(get("/api/v1/holdings/acme/finance", &cookie))
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                StatusCode::INTERNAL_SERVER_ERROR,
                "legacy root masks journal purchase denial as INTERNAL_ERROR"
            );
            assert_eq!(body(response).await["error"]["code"], "INTERNAL_ERROR");
        }
    })
    .await;
}

#[tokio::test]
async fn missing_chart_preserves_the_root_transport_error() {
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let cookie = format!("__Host-erpx-product={}", p.maker_token.expose());
        let response = router(&p, PackageEnforcementMode::Enforced)
            .oneshot(get("/api/v1/holdings/acme/finance", &cookie))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body(response).await["error"]["code"], "INTERNAL_ERROR");
    })
    .await;
}
