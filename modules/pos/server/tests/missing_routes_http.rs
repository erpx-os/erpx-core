//! Pin tests for the two POS route families that had no native handler:
//! the POS-owned startup-facts read (`GET .../pos/startup/facts`) and the
//! presentation-only checkout return (`GET .../pos/checkout/return`).
//! The real owner routers are exercised without a socket; mounting them in
//! composition remains the lead's integration step.
use erpx_platform_runtime_server::public::http_support::{
    body::to_bytes, body::Body, header, Request, Response, Router, StatusCode,
};
use erpx_platform_shared_server::public::BusinessError;
use erpx_pos_server::public::native_checkout_return::{
    checkout_return_router, CheckoutReturnTarget, CHECKOUT_RETURN_HTML, CHECKOUT_RETURN_PATH,
    RETURN_CSP,
};
use erpx_pos_server::public::startup_facts::{
    router_with_readers, FactsFuture, FactsTarget, StartupFacts, StartupFactsRead, FACTS_PATH,
    REGISTERS_SQL, SETTINGS_SQL,
};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

const HOST: &str = "acme.example.test";

#[derive(Default)]
struct Recorded(Mutex<Vec<(String, Option<String>)>>);

struct FakeRead {
    tag: &'static str,
    recorded: Arc<Recorded>,
    fail: bool,
}

impl StartupFactsRead for FakeRead {
    fn load<'a>(
        &'a self,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> FactsFuture<'a, StartupFacts> {
        self.recorded
            .0
            .lock()
            .unwrap()
            .push((company.to_owned(), branch.map(str::to_owned)));
        let fail = self.fail;
        let register_id = format!("reg-{}", self.tag);
        Box::pin(async move {
            if fail {
                return Err(BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::Unavailable,
                    "POS_STARTUP_FACTS_UNAVAILABLE",
                    "The native POS startup reader is unavailable.",
                ));
            }
            Ok(StartupFacts {
                settings: Some(erpx_pos_server::public::startup_facts::Settings {
                    version: 3,
                    accounting_prepared_by: Some("maker".to_owned()),
                    accounting_approved_by: None,
                }),
                registers: vec![erpx_pos_server::public::startup_facts::Register {
                    id: register_id,
                    branch_id: "branch-1".to_owned(),
                    warehouse_id: "warehouse-1".to_owned(),
                    name: "Front".to_owned(),
                    mode: "restaurant".to_owned(),
                    active: true,
                    version: 2,
                }],
            })
        })
    }
}

fn facts_router(recorded: Arc<Recorded>, fail: bool) -> Router {
    router_with_readers(vec![(
        FactsTarget {
            host: HOST.to_owned(),
            holding_slug: "acme".to_owned(),
        },
        Arc::new(FakeRead {
            tag: "acme",
            recorded,
            fail,
        }) as Arc<dyn StartupFactsRead>,
    )])
    .unwrap()
}

fn get(path: &str, host: Option<&str>) -> Request {
    let mut builder = Request::builder().uri(path);
    if let Some(host) = host {
        builder = builder.header(header::HOST, host);
    }
    builder.body(Body::empty()).unwrap()
}

async fn body_text(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn startup_sql_pins_owner_registered_literals() {
    assert_eq!(
        SETTINGS_SQL,
        "SELECT version,accounting_prepared_by,accounting_approved_by FROM pos_settings WHERE company_id=$1"
    );
    assert_eq!(
        REGISTERS_SQL,
        "SELECT id,branch_id,warehouse_id,name,mode,active,version FROM pos_registers WHERE company_id=$1 AND ($2::text IS NULL OR branch_id=$3) ORDER BY id"
    );
    assert_eq!(
        FACTS_PATH,
        "/api/v1/holdings/{holding_slug}/pos/startup/facts"
    );
}

#[tokio::test]
async fn startup_facts_serves_registered_holding_and_forwards_branch_scope() {
    let recorded = Arc::new(Recorded::default());
    let router = facts_router(recorded.clone(), false);
    let request = Request::builder()
        .uri("/api/v1/holdings/acme/pos/startup/facts")
        .header(header::HOST, HOST)
        .header("x-erpx-context-company", "company-1")
        .header("x-erpx-workspace-branch", "branch-1")
        .body(Body::empty())
        .unwrap();
    let response = router.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    let value: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(value["data"]["workspace"]["configured"], true);
    assert_eq!(value["data"]["workspace"]["settingsVersion"], 3);
    assert_eq!(value["data"]["workspace"]["accountingPrepared"], true);
    assert_eq!(value["data"]["workspace"]["accountingApproved"], false);
    assert_eq!(value["data"]["workspace"]["registers"][0]["id"], "reg-acme");
    assert_eq!(
        recorded.0.lock().unwrap().as_slice(),
        [("company-1".to_owned(), Some("branch-1".to_owned()))]
    );
}

#[tokio::test]
async fn startup_facts_company_scope_binds_no_branch() {
    let recorded = Arc::new(Recorded::default());
    let router = facts_router(recorded.clone(), false);
    let request = Request::builder()
        .uri("/api/v1/holdings/acme/pos/startup/facts")
        .header(header::HOST, HOST)
        .header("x-erpx-context-company", "company-1")
        .body(Body::empty())
        .unwrap();
    let response = router.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    // Company scope: branch is None so SQL $2 binds NULL and admits all registers.
    assert_eq!(
        recorded.0.lock().unwrap().as_slice(),
        [("company-1".to_owned(), None)]
    );
}

#[tokio::test]
async fn startup_facts_fails_closed() {
    let recorded = Arc::new(Recorded::default());
    let router = facts_router(recorded, false);

    // Unknown host.
    let request = Request::builder()
        .uri("/api/v1/holdings/acme/pos/startup/facts")
        .header(header::HOST, "other.example.test")
        .header("x-erpx-context-company", "company-1")
        .body(Body::empty())
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // Missing company header.
    let response = router
        .clone()
        .oneshot(get("/api/v1/holdings/acme/pos/startup/facts", Some(HOST)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let value: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
    assert_eq!(value["error"]["code"], "POS_STARTUP_FACTS_COMPANY_INVALID");

    // Duplicate company header.
    let request = Request::builder()
        .uri("/api/v1/holdings/acme/pos/startup/facts")
        .header(header::HOST, HOST)
        .header("x-erpx-context-company", "company-1")
        .header("x-erpx-context-company", "company-2")
        .body(Body::empty())
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Invalid slug.
    let request = Request::builder()
        .uri("/api/v1/holdings/ACME/pos/startup/facts")
        .header(header::HOST, HOST)
        .header("x-erpx-context-company", "company-1")
        .body(Body::empty())
        .unwrap();
    let response = router.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[test]
fn startup_facts_rejects_bad_configuration() {
    let recorded = Arc::new(Recorded::default());
    let reader = || {
        Arc::new(FakeRead {
            tag: "acme",
            recorded: recorded.clone(),
            fail: false,
        }) as Arc<dyn StartupFactsRead>
    };
    let target = || FactsTarget {
        host: HOST.to_owned(),
        holding_slug: "acme".to_owned(),
    };
    assert!(router_with_readers(vec![(target(), reader())]).is_ok());
    assert!(router_with_readers(vec![(target(), reader()), (target(), reader())]).is_err());
    assert!(router_with_readers(vec![]).is_err());
}

#[tokio::test]
async fn checkout_return_serves_exact_retained_page() {
    let router = checkout_return_router(vec![CheckoutReturnTarget {
        host: HOST.to_owned(),
        holding_slug: "acme".to_owned(),
    }])
    .unwrap();
    let response = router
        .oneshot(get("/api/v1/holdings/acme/pos/checkout/return", Some(HOST)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/html; charset=utf-8"
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        response.headers()[header::CONTENT_SECURITY_POLICY],
        RETURN_CSP
    );
    assert_eq!(
        response.headers()[header::X_CONTENT_TYPE_OPTIONS],
        "nosniff"
    );
    assert_eq!(body_text(response).await, CHECKOUT_RETURN_HTML);
    assert_eq!(
        CHECKOUT_RETURN_PATH,
        "/api/v1/holdings/{holding_slug}/pos/checkout/return"
    );
}

#[tokio::test]
async fn checkout_return_fails_closed_for_unregistered_targets() {
    let router = checkout_return_router(vec![CheckoutReturnTarget {
        host: HOST.to_owned(),
        holding_slug: "acme".to_owned(),
    }])
    .unwrap();

    let unknown_host = router
        .clone()
        .oneshot(get(
            "/api/v1/holdings/acme/pos/checkout/return",
            Some("other.example.test"),
        ))
        .await
        .unwrap();
    assert_eq!(unknown_host.status(), StatusCode::NOT_FOUND);
    let value: serde_json::Value = serde_json::from_str(&body_text(unknown_host).await).unwrap();
    assert_eq!(value["error"]["code"], "NOT_FOUND");

    let unknown_slug = router
        .clone()
        .oneshot(get(
            "/api/v1/holdings/other/pos/checkout/return",
            Some(HOST),
        ))
        .await
        .unwrap();
    assert_eq!(unknown_slug.status(), StatusCode::NOT_FOUND);

    let invalid_slug = router
        .oneshot(get("/api/v1/holdings/ACME/pos/checkout/return", Some(HOST)))
        .await
        .unwrap();
    assert_eq!(invalid_slug.status(), StatusCode::NOT_FOUND);
}

#[test]
fn checkout_return_rejects_bad_configuration() {
    let target = || CheckoutReturnTarget {
        host: HOST.to_owned(),
        holding_slug: "acme".to_owned(),
    };
    assert!(checkout_return_router(vec![target()]).is_ok());
    assert!(checkout_return_router(vec![target(), target()]).is_err());
    assert!(checkout_return_router(vec![]).is_err());
}
