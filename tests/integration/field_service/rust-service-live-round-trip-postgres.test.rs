#![allow(dead_code)]
#[expect(
    unused_imports,
    reason = "Shared fixture reexports helpers used by other test targets"
)]
#[path = "../../support/field_service/parts.rs"]
mod facts;
use axum::http::HeaderMap;
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_composition::business_http::BusinessScopeSlugs;
use erpx_platform_composition::field_attachment_intake_http::{
    FieldIntakeMode, FieldIntakePolicy, FieldIntakeProviderReadiness, FieldIntakeProviderStatus,
    FieldIntakeTarget, field_intake_router,
};
use erpx_platform_composition::field_service_http::{
    FieldServiceHttpTarget, field_service_http_router,
};
use erpx_platform_composition::field_service_parts::{
    FieldServicePartsAdministration, FieldServicePartsConfiguration, FieldServicePartsEnvironment,
    OtherPost, VisitDispatcher,
};
use erpx_platform_composition::field_service_reservation_read::{
    FieldServiceReservationReadConfiguration, FieldServiceReservationReadService,
};
use erpx_platform_composition::field_service_reservation_read_http::{
    FieldServiceReadScopeHeaders, FieldServiceReservationReadTarget,
    field_service_reservation_read_router,
};
use erpx_platform_composition::field_upload_http::{FieldUploadTarget, field_upload_router};
use erpx_platform_composition::service_company_ownership::ServiceCompanyOwnership;
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, HoldingId};
use facts::*;
use std::future::Future;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

struct Scope;

impl BusinessScopeSlugs for Scope {
    fn slugs(&self, _: &HeaderMap) -> Result<(Option<String>, Option<String>), BusinessError> {
        Ok((None, None))
    }
}

fn hdrs(cookie: Option<&str>, key: Option<&str>) -> Vec<(String, String)> {
    hdrs_as(cookie, key, "field-fixture-a")
}

fn hdrs_as(cookie: Option<&str>, key: Option<&str>, assignment: &str) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        ("x-erpx-context-company".to_owned(), "company".to_owned()),
        (
            "x-erpx-context-assignment".to_owned(),
            assignment.to_owned(),
        ),
        ("x-erpx-context-revision".to_owned(), "8".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            "3".to_owned(),
        ),
    ];
    if let Some(cookie) = cookie {
        headers.push(("cookie".to_owned(), cookie.to_owned()));
    }
    if let Some(key) = key {
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
    }
    headers
}

fn exchange(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> (u16, serde_json::Value) {
    exchange_bytes(addr, method, path, headers, body.map(String::into_bytes))
}

fn exchange_bytes(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
) -> (u16, serde_json::Value) {
    let mut stream = TcpStream::connect(addr).expect("connect test server");
    stream
        .set_read_timeout(Some(Duration::from_secs(120)))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(120)))
        .expect("write timeout");
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: acme.example.test\r\n");
    for (name, value) in &headers {
        if !name.eq_ignore_ascii_case("host") {
            req.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    if let Some(body) = &body {
        req.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    req.push_str("connection: close\r\n\r\n");
    let mut wire = req.into_bytes();
    if let Some(body) = &body {
        wire.extend_from_slice(body);
    }
    stream.write_all(&wire).expect("write request");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read response");
    let text = String::from_utf8(raw).expect("response utf8");
    let (head, reply) = text.split_once("\r\n\r\n").expect("response head");
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|token| token.parse().ok())
        .expect("response status");
    let value: serde_json::Value =
        serde_json::from_str(reply).unwrap_or_else(|_| panic!("response json: {reply}"));
    (status, value)
}

async fn call(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> (u16, serde_json::Value) {
    let method = method.to_owned();
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || exchange(addr, &method, &path, headers, body))
        .await
        .expect("http exchange task")
}

async fn call_bytes(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
) -> (u16, serde_json::Value) {
    let method = method.to_owned();
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || exchange_bytes(addr, &method, &path, headers, body))
        .await
        .expect("http exchange task")
}

async fn post_json(
    addr: std::net::SocketAddr,
    cookie: &str,
    assignment: &str,
    key: &str,
    body: String,
) -> (u16, serde_json::Value) {
    let mut headers = hdrs_as(Some(cookie), Some(key), assignment);
    headers.push(("content-type".to_owned(), "application/json".to_owned()));
    call(
        addr,
        "POST",
        "/api/v1/holdings/acme/field-service",
        headers,
        Some(body),
    )
    .await
}

async fn serve(app: axum::Router) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test server");
    let addr = listener.local_addr().expect("test server addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

fn router(p: &Parts) -> axum::Router {
    let policy = Arc::new(account::fixture::account::policy());
    let registry = account::fixture::account::holding_registry();
    let parts_config = FieldServicePartsConfiguration::new(
        FieldServicePartsEnvironment::Development,
        HoldingId::new("h001").unwrap(),
        CompanyId::new("company").unwrap(),
        PackageEnforcementMode::Enforced,
    )
    .unwrap();
    let parts = Arc::new(FieldServicePartsAdministration::new(
        p.review.authorizer.clone(),
        parts_config,
        p.review.system.scenario.clock.clone(),
        p.review.system.scenario.clock.clone(),
    ));
    let visit = Arc::new(VisitDispatcher {
        clock: p.review.system.scenario.clock.clone(),
        allow_visits: true,
        allow_completion: true,
        allow_recovery: false,
        allow_cancel: false,
        allow_billing: true,
    }) as Arc<dyn OtherPost>;
    let post = field_service_http_router(
        policy.clone(),
        registry.clone(),
        Arc::new(Scope),
        vec![FieldServiceHttpTarget::new_private_creates(
            "acme.example.test".into(),
            "acme".into(),
            parts,
            None,
            None,
            (Some(visit), None, None),
            (true, true),
        )],
    )
    .unwrap();
    let read_config = FieldServiceReservationReadConfiguration::new(
        FieldServicePartsEnvironment::Development,
        HoldingId::new("h001").unwrap(),
        CompanyId::new("company").unwrap(),
        Arc::new(current_package_catalogue().unwrap()),
    )
    .unwrap()
    .with_issues()
    .with_visits()
    .with_completions()
    .with_billings();
    let read_service = Arc::new(FieldServiceReservationReadService::new(
        p.review.authorizer.clone(),
        read_config,
        p.review.system.scenario.clock.clone(),
    ));
    let read = field_service_reservation_read_router(
        policy,
        registry,
        Arc::new(FieldServiceReadScopeHeaders),
        vec![FieldServiceReservationReadTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            service: read_service,
        }],
    )
    .unwrap();
    post.merge(read)
}

async fn deny_write(p: &Parts, now: i64) {
    let mut tx = p.pool().raw().begin().await.unwrap();
    let inserted = sqlx::query(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) SELECT company_id,role_id,2,$1::jsonb,grantable_json,scopes_json,'synthetic',$2 FROM iam_role_revisions WHERE company_id='*' AND role_id='custom_field_parts' AND revision=1",
    )
    .bind(serde_json::json!(["records.read", "module.field_service.read"]).to_string())
    .bind(now)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(inserted.rows_affected(), 1);
    let updated = sqlx::query(
        "UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_field_parts' AND published_revision=1 AND status='active' AND NOT built_in",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(updated.rows_affected(), 1);
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn service_live_reserve_round_trip_replay_and_denied_role() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let now = p.review.system.scenario.clock.now().get();
        let central = account::login(&p.review.system, "a@example.test", None).await;
        let child = account::child(&p.review.system, &central, account::ACME).await;
        sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES($1,'fixture-a','company','field-fixture-a',3,8,$2,$3)")
            .bind(&child.result.session_id)
            .bind(now + 3_600_000)
            .bind(now)
            .execute(p.pool().raw())
            .await
            .unwrap();
        let cookie = format!("__Host-erpx-product={}", child.token.expose());
        let addr = serve(router(&p)).await;
        let pool = p.pool().raw();
        let body = format!(
            r#"{{"id":"reserve-order","action":"reserve-part","expectedVersion":1,"warehouseId":"warehouse","productId":"product","quantityMilli":1000,"expiresAt":{},"reason":"Synthetic live Service reservation"}}"#,
            now + 3_600_000
        );

        let mut uh = hdrs(None, Some("service-live-reserve-1"));
        uh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, unauthenticated) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/field-service",
            uh,
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 401, "{unauthenticated}");
        assert_eq!(p.counts("service-live-reserve-1").await, (0, 0, 0, 0, 0));

        let mut ch = hdrs(Some(&cookie), Some("service-live-reserve-1"));
        ch.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/field-service",
            ch.clone(),
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        assert_eq!(created["data"]["id"], "reserve-order", "{created}");
        assert_eq!(created["data"]["version"], 2, "{created}");

        let (status, replay) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/field-service",
            ch,
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{replay}");
        assert_eq!(replay["data"], created["data"], "{replay}");
        assert_eq!(p.counts("service-live-reserve-1").await, (1, 1, 1, 0, 1));

        let read_path =
            "/api/v1/holdings/acme/field-service/reserve-order/reservations/field-part-service-live-reserve-1";
        let (status, read) = call(addr, "GET", read_path, hdrs(Some(&cookie), None), None).await;
        assert_eq!(status, 200, "{read}");
        assert_eq!(read["reservation"]["quantityMilli"], 1000, "{read}");
        assert_eq!(
            read["event"]["reason"],
            "Synthetic live Service reservation",
            "{read}"
        );
        assert_eq!(read["receipt"]["id"], "reserve-order", "{read}");
        assert_eq!(read["receipt"]["version"], 2, "{read}");
        assert_eq!(read["stock"]["quantityMilli"], 5000, "{read}");
        assert_eq!(read["context"]["userId"], "fixture-a", "{read}");

        let (status, missing) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/field-service/reserve-order/reservations/field-part-never-created",
            hdrs(Some(&cookie), None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{missing}");

        let reservation: (String, String, i64) = sqlx::query_as(
            "SELECT warehouse_id,product_id,quantity_milli FROM field_service_part_reservations WHERE id='field-part-service-live-reserve-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            reservation,
            ("warehouse".to_owned(), "product".to_owned(), 1000)
        );
        let order_version: i64 =
            sqlx::query_scalar("SELECT version::bigint FROM field_service_orders WHERE id='reserve-order'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(order_version, 2);

        deny_write(&p, now).await;

        let (status, read_after_deny) =
            call(addr, "GET", read_path, hdrs(Some(&cookie), None), None).await;
        assert_eq!(status, 200, "{read_after_deny}");
        assert_eq!(
            read_after_deny["reservation"]["quantityMilli"], 1000,
            "{read_after_deny}"
        );

        let mut dh = hdrs(Some(&cookie), Some("service-live-denied-1"));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/field-service",
            dh,
            Some(body),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        assert_eq!(p.counts("service-live-denied-1").await, (0, 0, 0, 0, 0));
        assert_eq!(p.counts("service-live-reserve-1").await, (1, 1, 1, 0, 1));
        let after: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM field_service_part_reservations WHERE order_id='reserve-order' AND id='field-part-service-live-reserve-1'),\
             (SELECT version::bigint FROM field_service_orders WHERE id='reserve-order')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, 2));
    })
    .await;
}

#[tokio::test]
async fn service_live_journey_issue_complete_billing_replay_and_denial() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let now = p.review.system.scenario.clock.now().get();
        setup_agreement_review_facts(&p, now).await;
        let central = account::login(&p.review.system, "a@example.test", None).await;
        let child = account::child(&p.review.system, &central, account::ACME).await;
        sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES($1,'fixture-a','company','field-fixture-a',3,8,$2,$3)")
            .bind(&child.result.session_id)
            .bind(now + 3_600_000)
            .bind(now)
            .execute(p.pool().raw())
            .await
            .unwrap();
        let cookie = format!("__Host-erpx-product={}", child.token.expose());
        let review = account::login(&p.review.system, "b@example.test", None).await;
        let review_child = account::child(&p.review.system, &review, account::ACME).await;
        sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES($1,'fixture-b','company','agreement-reviewer-b',3,8,$2,$3)")
            .bind(&review_child.result.session_id)
            .bind(now + 3_600_000)
            .bind(now)
            .execute(p.pool().raw())
            .await
            .unwrap();
        let reviewer_cookie = format!("__Host-erpx-product={}", review_child.token.expose());
        let addr = serve(router(&p)).await;
        let pool = p.pool().raw();
        let version_of = |pool: &'_ sqlx::PgPool| {
            let pool = pool.clone();
            async move {
                sqlx::query_scalar::<_, i64>(
                    "SELECT version::bigint FROM field_service_orders WHERE id='reserve-order'",
                )
                .fetch_one(&pool)
                .await
                .unwrap()
            }
        };

        let unknown = format!(
            r#"{{"id":"no-such-order","action":"reserve-part","expectedVersion":1,"warehouseId":"warehouse","productId":"product","quantityMilli":1000,"expiresAt":{},"reason":"Synthetic unknown order denial"}}"#,
            now + 3_600_000
        );
        let (status, denied) = post_json(
            addr,
            &cookie,
            "field-fixture-a",
            "service-live-journey-unknown",
            unknown,
        )
        .await;
        assert_eq!(status, 404, "{denied}");
        assert_eq!(
            p.counts("service-live-journey-unknown").await,
            (0, 0, 0, 0, 0)
        );

        let reserve = format!(
            r#"{{"id":"reserve-order","action":"reserve-part","expectedVersion":1,"warehouseId":"warehouse","productId":"product","quantityMilli":1000,"expiresAt":{},"reason":"Synthetic live Service journey reservation"}}"#,
            now + 3_600_000
        );
        let (status, reserved) = post_json(
            addr,
            &cookie,
            "field-fixture-a",
            "service-live-journey-reserve",
            reserve,
        )
        .await;
        assert_eq!(status, 200, "{reserved}");
        assert_eq!(reserved["data"]["id"], "reserve-order", "{reserved}");
        assert_eq!(reserved["data"]["version"], 2, "{reserved}");

        let (status, dispatched) = post_json(
            addr,
            &cookie,
            "field-fixture-a",
            "service-live-journey-dispatch",
            r#"{"id":"reserve-order","action":"dispatch","expectedVersion":2,"reason":"Synthetic live dispatch"}"#.to_owned(),
        )
        .await;
        assert_eq!(status, 200, "{dispatched}");
        assert_eq!(dispatched["data"]["version"], 3, "{dispatched}");

        let (status, started) = post_json(
            addr,
            &cookie,
            "field-fixture-a",
            "service-live-journey-start",
            r#"{"id":"reserve-order","action":"start","expectedVersion":3,"reason":"Synthetic live start"}"#.to_owned(),
        )
        .await;
        assert_eq!(status, 200, "{started}");
        assert_eq!(started["data"]["version"], 4, "{started}");

        let issue = r#"{"id":"reserve-order","action":"issue-part","expectedVersion":4,"reservationId":"field-part-service-live-journey-reserve","quantityMilli":1000,"entryDate":"2026-01-10","allocations":[],"reason":"Synthetic live Service journey issue"}"#.to_owned();
        let (status, issued) = post_json(
            addr,
            &cookie,
            "field-fixture-a",
            "service-live-journey-issue",
            issue.clone(),
        )
        .await;
        assert_eq!(status, 200, "{issued}");
        assert_eq!(issued["data"]["version"], 5, "{issued}");
        let issue_counts = p.counts("service-live-journey-issue").await;
        assert_eq!(issue_counts.0, 1, "{issued}");
        assert_eq!(issue_counts.3, 1, "{issued}");

        let (status, issued_replay) = post_json(
            addr,
            &cookie,
            "field-fixture-a",
            "service-live-journey-issue",
            issue,
        )
        .await;
        assert_eq!(status, 200, "{issued_replay}");
        assert_eq!(issued_replay["data"], issued["data"], "{issued_replay}");
        assert_eq!(
            p.counts("service-live-journey-issue").await,
            issue_counts
        );
        assert_eq!(version_of(pool).await, 5);

        let issue_read_path =
            "/api/v1/holdings/acme/field-service/reserve-order/issues/service-live-journey-issue";
        let (status, issue_read) = call(addr, "GET", issue_read_path, hdrs(Some(&cookie), None), None).await;
        assert_eq!(status, 200, "{issue_read}");
        assert_eq!(issue_read["receipt"]["id"], "reserve-order", "{issue_read}");
        assert_eq!(issue_read["receipt"]["version"], 5, "{issue_read}");
        assert!(issue_read["event"]["journalId"].is_string(), "{issue_read}");
        let journal_id = issue_read["event"]["journalId"].as_str().unwrap();
        let posted = sqlx::query(
            "UPDATE finance_journals SET status='posted' WHERE id=$1 AND status='draft'",
        )
        .bind(journal_id)
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(posted.rows_affected(), 1, "{issue_read}");

        let complete = r#"{"id":"reserve-order","action":"complete","expectedVersion":5,"laborMinutes":30,"evidence":"Synthetic completed work","customerConfirmation":"Customer accepted","reason":"Synthetic live completion"}"#.to_owned();
        let (status, completed) = post_json(
            addr,
            &cookie,
            "field-fixture-a",
            "service-live-journey-complete",
            complete.clone(),
        )
        .await;
        assert_eq!(status, 200, "{completed}");
        assert_eq!(completed["data"]["version"], 6, "{completed}");
        let complete_counts = p.counts("service-live-journey-complete").await;
        assert_eq!(complete_counts.0, 1, "{completed}");

        let (status, completed_replay) = post_json(
            addr,
            &cookie,
            "field-fixture-a",
            "service-live-journey-complete",
            complete,
        )
        .await;
        assert_eq!(status, 200, "{completed_replay}");
        assert_eq!(
            completed_replay["data"], completed["data"],
            "{completed_replay}"
        );
        assert_eq!(
            p.counts("service-live-journey-complete").await,
            complete_counts
        );
        assert_eq!(version_of(pool).await, 6);

        let visit_read_path =
            "/api/v1/holdings/acme/field-service/visits/service-live-journey-complete";
        let (status, visit_read) = call(addr, "GET", visit_read_path, hdrs(Some(&cookie), None), None).await;
        assert_eq!(status, 200, "{visit_read}");
        assert_eq!(visit_read["receipt"]["version"], 6, "{visit_read}");
        assert_eq!(visit_read["event"]["action"], "complete", "{visit_read}");

        sqlx::query("INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,created_at,updated_at)VALUES('billing-ar','company','chart','120','Receivable','asset','THB',1,'receivable',0,0),('billing-revenue','company','chart','420','Revenue','revenue','THB',0,'none',0,0)")
            .execute(pool)
            .await
            .unwrap();

        let billing = r#"{"id":"reserve-order","action":"release-billing","expectedVersion":6,"reason":"Synthetic independent billing release"}"#.to_owned();
        let (status, released) = post_json(
            addr,
            &reviewer_cookie,
            "agreement-reviewer-b",
            "service-live-journey-billing",
            billing.clone(),
        )
        .await;
        assert_eq!(status, 200, "{released}");
        assert_eq!(released["data"]["version"], 7, "{released}");
        let billing_counts = p.counts("service-live-journey-billing").await;
        assert_eq!(billing_counts.0, 1, "{released}");

        let (status, released_replay) = post_json(
            addr,
            &reviewer_cookie,
            "agreement-reviewer-b",
            "service-live-journey-billing",
            billing,
        )
        .await;
        assert_eq!(status, 200, "{released_replay}");
        assert_eq!(released_replay["data"], released["data"], "{released_replay}");
        assert_eq!(
            p.counts("service-live-journey-billing").await,
            billing_counts
        );
        assert_eq!(version_of(pool).await, 7);

        let billing_read_path =
            "/api/v1/holdings/acme/field-service/billings/service-live-journey-billing";
        let (status, billing_read) = call(
            addr,
            "GET",
            billing_read_path,
            hdrs_as(Some(&reviewer_cookie), None, "agreement-reviewer-b"),
            None,
        )
        .await;
        assert_eq!(status, 200, "{billing_read}");
        assert_eq!(billing_read["release"]["amountMinor"], 10000, "{billing_read}");
        assert_eq!(billing_read["event"]["action"], "release-billing", "{billing_read}");
        assert_eq!(billing_read["receipt"]["version"], 7, "{billing_read}");

        let release_row: (i64, String) = sqlx::query_as(
            "SELECT amount_minor::bigint,status FROM field_service_billing_releases WHERE id='field-billing-service-live-journey-billing'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(release_row, (10000, "released".to_owned()));
        let invoice_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_invoices WHERE id='field-invoice-service-live-journey-billing' AND status='draft' AND total_minor=10000",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(invoice_count, 1);

        let (status, wrong_holding) = call(
            addr,
            "GET",
            "/api/v1/holdings/wrong/field-service/billings/service-live-journey-billing",
            hdrs_as(Some(&reviewer_cookie), None, "agreement-reviewer-b"),
            None,
        )
        .await;
        assert_eq!(status, 404, "{wrong_holding}");
        assert!(
            !wrong_holding.to_string().contains("amountMinor"),
            "{wrong_holding}"
        );

        let (status, unknown_billing) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/field-service/billings/service-live-journey-never-created",
            hdrs_as(Some(&reviewer_cookie), None, "agreement-reviewer-b"),
            None,
        )
        .await;
        assert_eq!(status, 404, "{unknown_billing}");
        assert_eq!(version_of(pool).await, 7);
    })
    .await;
}

struct Ready;

impl FieldIntakeProviderReadiness for Ready {
    fn probe(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<FieldIntakeProviderStatus, BusinessError>> + Send + '_>>
    {
        Box::pin(async {
            Ok(FieldIntakeProviderStatus {
                scanner_enabled: true,
                scanner_ready: true,
                preview_ready: true,
            })
        })
    }
}

fn files_router(p: &Parts, root: &std::path::Path) -> axum::Router {
    let policy = Arc::new(account::fixture::account::policy());
    let registry = account::fixture::account::holding_registry();
    let target = FieldIntakeTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        holding: HoldingId::new("h001").unwrap(),
        company: ServiceCompanyOwnership::RegisteredHolding,
        companies: None,
        authorizer: p.review.authorizer.clone(),
        catalogue: Arc::new(current_package_catalogue().unwrap()),
        clock: p.review.system.scenario.clock.clone(),
        policy: FieldIntakePolicy {
            mode: FieldIntakeMode::Enabled,
            uploads_frozen: false,
        },
        readiness: Arc::new(Ready),
    };
    let files = FieldUploadTarget {
        intake: Arc::new(target.clone()),
        pool: p.pool().raw().clone(),
        writer: erpx_files_server::public::field_visit_upload::LocalFieldQuarantineWriter::open(
            root, 2,
        )
        .unwrap(),
        store: erpx_files_server::public::attachment_scan::LocalSanitizationStore::open(root, 2)
            .unwrap(),
    };
    field_intake_router(
        policy.clone(),
        registry.clone(),
        Arc::new(FieldServiceReadScopeHeaders),
        vec![target],
    )
    .unwrap()
    .merge(
        field_upload_router(
            policy,
            registry,
            Arc::new(FieldServiceReadScopeHeaders),
            vec![files],
        )
        .unwrap(),
    )
}

#[tokio::test]
async fn service_live_visit_files_upload_and_reread_all_purposes() {
    account::with_system(|system| async move {
        let p = setup_workspace(system).await;
        let central = account::login(&p.review.system, "a@example.test", None).await;
        let child = account::child(&p.review.system, &central, account::ACME).await;
        let now = p.review.system.scenario.clock.now().get();
        sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES($1,'fixture-a','company','field-fixture-a',3,8,$2,$3)")
            .bind(&child.result.session_id)
            .bind(now + 3_600_000)
            .bind(now)
            .execute(p.pool().raw())
            .await
            .unwrap();
        let cookie = format!("__Host-erpx-product={}", child.token.expose());
        let root = tempfile::tempdir().unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                root.path(),
                std::fs::Permissions::from_mode(0o700),
            )
            .unwrap();
        }
        let addr = serve(files_router(&p, root.path())).await;
        let png: Vec<u8> = b"\x89PNGabcdefgh\0\0\0\0IEND\xaeB`\x82".to_vec();
        let pdf: Vec<u8> = b"%PDF-1.4\n%%EOF".to_vec();
        let cases: [(&str, &str, &str, Vec<u8>); 4] = [
            ("site_photo", "photo.png", "image/png", png.clone()),
            (
                "technician_report",
                "report.pdf",
                "application/pdf",
                pdf.clone(),
            ),
            (
                "signed_job_sheet",
                "job-sheet.pdf",
                "application/pdf",
                pdf.clone(),
            ),
            (
                "exception_evidence",
                "evidence.pdf",
                "application/pdf",
                pdf,
            ),
        ];
        for (purpose, filename, media, bytes) in cases {
            let mut headers = hdrs(Some(&cookie), Some(&format!("service-live-file-set-{purpose}")));
            headers.push(("content-type".to_owned(), "application/json".to_owned()));
            let create_body = format!(
                r#"{{"targetType":"field_service_visit","targetId":"issue-order","componentKind":"record","purposeKey":"{purpose}","expectedTargetVersion":3}}"#
            );
            let (status, created) = call(
                addr,
                "POST",
                "/api/v1/holdings/acme/field-service/attachment-sets",
                headers,
                Some(create_body),
            )
            .await;
            assert_eq!(status, 201, "{purpose}: {created}");
            let set_id = created["data"]["id"].as_str().unwrap().to_owned();
            assert_eq!(created["data"]["purposeKey"], purpose, "{created}");

            let reserve_path =
                format!("/api/v1/holdings/acme/field-service/attachment-sets/{set_id}/files");
            let mut headers = hdrs(
                Some(&cookie),
                Some(&format!("service-live-file-reserve-{purpose}")),
            );
            headers.push(("content-type".to_owned(), "application/json".to_owned()));
            let reserve_body = format!(
                r#"{{"filename":"{filename}","mediaType":"{media}","bytes":{}}}"#,
                bytes.len()
            );
            let (status, reserved) = call(addr, "POST", &reserve_path, headers, Some(reserve_body)).await;
            assert_eq!(status, 201, "{purpose}: {reserved}");
            let upload_url = reserved["data"]["uploadUrl"].as_str().unwrap().to_owned();
            let link_id = reserved["data"]["attachmentLinkId"].as_str().unwrap().to_owned();

            let mut headers = hdrs(Some(&cookie), Some(&format!("service-live-file-put-{purpose}")));
            headers.push(("content-type".to_owned(), media.to_owned()));
            let (status, uploaded) =
                call_bytes(addr, "PUT", &upload_url, headers, Some(bytes)).await;
            assert_eq!(status, 202, "{purpose}: {uploaded}");
            assert_eq!(uploaded["data"]["status"], "scan_pending", "{uploaded}");
            assert!(uploaded["data"]["sourceId"].is_string(), "{uploaded}");

            let list_path = format!(
                "/api/v1/holdings/acme/field-service/attachment-sets?targetType=field_service_visit&targetId=issue-order&purposeKey={purpose}&componentKind=record"
            );
            let (status, listed) = call(addr, "GET", &list_path, hdrs(Some(&cookie), None), None).await;
            assert_eq!(status, 200, "{purpose}: {listed}");
            let sets = listed["data"].as_array().expect("attachment sets");
            let set = sets
                .iter()
                .find(|row| row["purposeKey"] == purpose && row["id"] == set_id)
                .unwrap_or_else(|| panic!("{purpose} set missing: {listed}"));
            let links = set["links"].as_array().expect("attachment links");
            let link = links
                .iter()
                .find(|row| row["id"] == link_id)
                .unwrap_or_else(|| panic!("{purpose} link missing: {set}"));
            assert_eq!(link["linkState"], "draft", "{link}");
            assert_eq!(link["sourceState"], "quarantined", "{link}");
            assert_eq!(link["filename"], filename, "{link}");
            assert_eq!(link["mediaType"], media, "{link}");

            let status_path =
                format!("/api/v1/holdings/acme/field-service/attachment-links/{link_id}/status");
            let (status, link_status) =
                call(addr, "GET", &status_path, hdrs(Some(&cookie), None), None).await;
            assert_eq!(status, 200, "{purpose}: {link_status}");
        }

        let counts: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM attachment_sets WHERE target_id='issue-order'),\
             (SELECT count(*)::bigint FROM attachments a JOIN attachment_links l ON l.attachment_id=a.id JOIN attachment_sets s ON s.id=l.set_id WHERE s.target_id='issue-order' AND a.source_state='quarantined')",
        )
        .fetch_one(p.pool().raw())
        .await
        .unwrap();
        assert_eq!(counts, (4, 4));
    })
    .await;
}
