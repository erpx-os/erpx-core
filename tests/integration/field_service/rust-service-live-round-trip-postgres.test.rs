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
use erpx_platform_composition::field_service_http::{
    FieldServiceHttpTarget, field_service_http_router,
};
use erpx_platform_composition::field_service_parts::{
    FieldServicePartsAdministration, FieldServicePartsConfiguration,
    FieldServicePartsEnvironment,
};
use erpx_platform_composition::field_service_reservation_read::{
    FieldServiceReservationReadConfiguration, FieldServiceReservationReadService,
};
use erpx_platform_composition::field_service_reservation_read_http::{
    FieldServiceReadScopeHeaders, FieldServiceReservationReadTarget,
    field_service_reservation_read_router,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, HoldingId};
use facts::*;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

struct Scope;

impl BusinessScopeSlugs for Scope {
    fn slugs(&self, _: &HeaderMap) -> Result<(Option<String>, Option<String>), BusinessError> {
        Ok((None, None))
    }
}

fn hdrs(cookie: Option<&str>, key: Option<&str>) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        ("x-erpx-context-company".to_owned(), "company".to_owned()),
        (
            "x-erpx-context-assignment".to_owned(),
            "field-fixture-a".to_owned(),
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
    if let Some(body) = &body {
        req.push_str(body);
    }
    stream.write_all(req.as_bytes()).expect("write request");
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
    let post = field_service_http_router(
        policy.clone(),
        registry.clone(),
        Arc::new(Scope),
        vec![FieldServiceHttpTarget::new_private_reserve(
            "acme.example.test".into(),
            "acme".into(),
            parts,
        )],
    )
    .unwrap();
    let read_config = FieldServiceReservationReadConfiguration::new(
        FieldServicePartsEnvironment::Development,
        HoldingId::new("h001").unwrap(),
        CompanyId::new("company").unwrap(),
        Arc::new(current_package_catalogue().unwrap()),
    )
    .unwrap();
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
