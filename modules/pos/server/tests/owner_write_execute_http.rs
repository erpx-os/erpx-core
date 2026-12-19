use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Request, StatusCode, body::to_bytes, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pos_server::public::actor_context::{
    PosActorContext, PosActorContextFuture, PosActorContextPort, session_required,
};
use erpx_pos_server::public::owner_writes_http::{
    PosOwnerWriteBackend, PosOwnerWriteExecuteFuture, PosOwnerWriteFuture, PosOwnerWriteRequest,
    PosOwnerWriteTarget, PosOwnerStatement, pos_owner_write_company_router,
    pos_owner_write_company_router_with_actor, pos_owner_write_router,
    pos_owner_write_router_with_actor,
};

fn acme_actor() -> PosActorContext {
    PosActorContext::new(
        "user-1",
        "assignment-1",
        "acme-co",
        None,
        None,
        Vec::new(),
        Vec::new(),
        false,
        false,
        false,
    )
}

struct StaticActor(PosActorContext);

impl PosActorContextPort for StaticActor {
    fn resolve<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        _headers: &'a HeaderMap,
    ) -> PosActorContextFuture<'a> {
        let actor = self.0.clone();
        Box::pin(async move { Ok(actor) })
    }
}

struct HostSensitiveActor;

impl PosActorContextPort for HostSensitiveActor {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        _headers: &'a HeaderMap,
    ) -> PosActorContextFuture<'a> {
        Box::pin(async move {
            if host == "acme.example.test" && holding_slug == "acme-co" {
                Ok(acme_actor())
            } else {
                Err(session_required())
            }
        })
    }
}

fn actor_port() -> Arc<dyn PosActorContextPort> {
    Arc::new(StaticActor(acme_actor()))
}
use serde_json::json;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

struct Fake {
    mode: Mutex<&'static str>,
    seen: Mutex<Vec<String>>,
    statements: Mutex<usize>,
}

impl Fake {
    fn new(mode: &'static str) -> Self {
        Self {
            mode: Mutex::new(mode),
            seen: Mutex::new(Vec::new()),
            statements: Mutex::new(0),
        }
    }
}

impl PosOwnerWriteBackend for Fake {
    fn statement<'a>(&'a self, _request: PosOwnerWriteRequest<'a>) -> PosOwnerWriteFuture<'a> {
        *self.statements.lock().unwrap() += 1;
        Box::pin(async {
            Ok(PosOwnerStatement {
                sql: "SELECT id FROM pos_product_images WHERE id=? AND company_id=?".to_owned(),
                values: vec![json!("image-1"), json!("acme-co")],
            })
        })
    }

    fn execute_plan<'a>(
        &'a self,
        request: PosOwnerWriteRequest<'a>,
    ) -> PosOwnerWriteExecuteFuture<'a> {
        self.seen.lock().unwrap().push(format!(
            "{}|{}|{}|{}|{}|{}",
            request.host,
            request.holding_slug,
            request.company,
            request.kind,
            request.key,
            serde_json::to_string(request.values).unwrap()
        ));
        let mode = *self.mode.lock().unwrap();
        Box::pin(async move {
            match mode {
                "execute" => Ok(Some(json!({"rows": [{"id": "image-1"}]}))),
                "sqlshape" => Ok(Some(json!({"sql": "SELECT id FROM pos_sales", "values": []}))),
                "deny" => Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PLAN_DENIED",
                    "Denied.",
                )),
                _ => Ok(None),
            }
        })
    }
}

fn target(backend: Arc<dyn PosOwnerWriteBackend>) -> PosOwnerWriteTarget {
    PosOwnerWriteTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }
}

fn request(uri: &'static str, origin: &'static str, body: &'static str) -> Request {
    request_with_host(uri, "acme.example.test", origin, body)
}

fn request_with_host(
    uri: &'static str,
    host: &'static str,
    origin: &'static str,
    body: &'static str,
) -> Request {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::HOST, host)
        .header(header::ORIGIN, origin)
        .header(header::CONTENT_TYPE, "application/json")
        .header("idempotency-key", "pos-owner-write-1")
        .body(erpx_platform_runtime_server::public::http_support::body::Body::from(
            body.to_owned(),
        ))
        .unwrap()
}

const BODY: &str =
    r#"{"company":"acme-co","kind":"pos_read_product_image","values":["image-1","acme-co"]}"#;

async fn reply(response: erpx_platform_runtime_server::public::http_support::Response) -> (StatusCode, serde_json::Value) {
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn owner_write_executes_with_full_payload_before_planning() {
    let fake = Arc::new(Fake::new("execute"));
    let router = pos_owner_write_router_with_actor(
        vec![target(fake.clone() as Arc<dyn PosOwnerWriteBackend>)],
        actor_port(),
    )
    .unwrap();
    let response = router
        .clone()
        .oneshot(request(
            "/api/v1/holdings/acme/pos/owner-write",
            "https://acme.example.test",
            BODY,
        ))
        .await
        .unwrap();
    let (status, payload) = reply(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(payload["data"]["rows"][0]["id"], json!("image-1"));
    assert_eq!(
        fake.seen.lock().unwrap().as_slice(),
        ["acme.example.test|acme|acme-co|pos_read_product_image|pos-owner-write-1|[\"image-1\",\"acme-co\"]"]
    );
    assert_eq!(*fake.statements.lock().unwrap(), 0);

    let forbidden = router
        .clone()
        .oneshot(request(
            "/api/v1/holdings/acme/pos/owner-write",
            "https://evil.test",
            BODY,
        ))
        .await
        .unwrap();
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
    let missing = router
        .oneshot(request(
            "/api/v1/holdings/other/pos/owner-write",
            "https://acme.example.test",
            BODY,
        ))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(fake.seen.lock().unwrap().len(), 1);
    assert_eq!(*fake.statements.lock().unwrap(), 0);
}

#[tokio::test]
async fn owner_write_defers_to_plan_and_denial_fails_closed() {
    let deferring = Arc::new(Fake::new("defer"));
    let router = pos_owner_write_router_with_actor(
        vec![target(deferring.clone() as Arc<dyn PosOwnerWriteBackend>)],
        actor_port(),
    )
    .unwrap();
    let response = router
        .clone()
        .oneshot(request(
            "/api/v1/holdings/acme/pos/owner-write",
            "https://acme.example.test",
            BODY,
        ))
        .await
        .unwrap();
    let (status, payload) = reply(response).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(payload["error"]["code"], json!("POS_OWNER_WRITE_EXECUTE_UNAVAILABLE"));
    assert!(payload.get("data").is_none(), "deferred plans must never leak SQL");
    assert_eq!(*deferring.statements.lock().unwrap(), 0);

    let denying = Arc::new(Fake::new("deny"));
    let router = pos_owner_write_router_with_actor(
        vec![target(denying.clone() as Arc<dyn PosOwnerWriteBackend>)],
        actor_port(),
    )
    .unwrap();
    let response = router
        .oneshot(request(
            "/api/v1/holdings/acme/pos/owner-write",
            "https://acme.example.test",
            BODY,
        ))
        .await
        .unwrap();
    let (status, payload) = reply(response).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(payload["error"]["code"], json!("PLAN_DENIED"));
    assert_eq!(*denying.statements.lock().unwrap(), 0);
}

#[tokio::test]
async fn company_owner_write_executes_and_unknown_company_is_not_found() {
    let fake = Arc::new(Fake::new("execute"));
    let router = pos_owner_write_company_router_with_actor(
        vec![(
            "acme-co".into(),
            fake.clone() as Arc<dyn PosOwnerWriteBackend>,
        )],
        actor_port(),
    )
    .unwrap();
    let response = router
        .clone()
        .oneshot(request(
            "/api/v1/companies/acme-co/pos/owner-write",
            "https://acme.example.test",
            BODY,
        ))
        .await
        .unwrap();
    let (status, payload) = reply(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(payload["data"]["rows"][0]["id"], json!("image-1"));
    assert_eq!(
        fake.seen.lock().unwrap().as_slice(),
        ["acme.example.test|acme-co|acme-co|pos_read_product_image|pos-owner-write-1|[\"image-1\",\"acme-co\"]"]
    );

    let missing = router
        .oneshot(request(
            "/api/v1/companies/other-co/pos/owner-write",
            "https://acme.example.test",
            BODY,
        ))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(fake.seen.lock().unwrap().len(), 1);
    assert_eq!(*fake.statements.lock().unwrap(), 0);
}

#[tokio::test]
async fn owner_write_without_actor_port_denies_before_backend() {
    let fake = Arc::new(Fake::new("execute"));
    let router = pos_owner_write_router(vec![target(
        fake.clone() as Arc<dyn PosOwnerWriteBackend>
    )])
    .unwrap();
    let response = router
        .oneshot(request(
            "/api/v1/holdings/acme/pos/owner-write",
            "https://acme.example.test",
            BODY,
        ))
        .await
        .unwrap();
    let (status, payload) = reply(response).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(payload["error"]["code"], json!("POS_ACTOR_SESSION_REQUIRED"));
    assert!(fake.seen.lock().unwrap().is_empty());
    assert_eq!(*fake.statements.lock().unwrap(), 0);
}

#[tokio::test]
async fn company_owner_write_resolves_actor_from_host_and_path_company() {
    let fake = Arc::new(Fake::new("execute"));
    let router = pos_owner_write_company_router_with_actor(
        vec![(
            "acme-co".into(),
            fake.clone() as Arc<dyn PosOwnerWriteBackend>,
        )],
        Arc::new(HostSensitiveActor),
    )
    .unwrap();
    let response = router
        .clone()
        .oneshot(request_with_host(
            "/api/v1/companies/acme-co/pos/owner-write",
            "acme.example.test:8443",
            "https://acme.example.test",
            BODY,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        fake.seen.lock().unwrap().as_slice(),
        ["acme.example.test|acme-co|acme-co|pos_read_product_image|pos-owner-write-1|[\"image-1\",\"acme-co\"]"]
    );

    let denied = router
        .oneshot(request_with_host(
            "/api/v1/companies/acme-co/pos/owner-write",
            "other.example.test",
            "https://acme.example.test",
            BODY,
        ))
        .await
        .unwrap();
    let (status, payload) = reply(denied).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(payload["error"]["code"], json!("POS_ACTOR_SESSION_REQUIRED"));
    assert_eq!(fake.seen.lock().unwrap().len(), 1);
    assert_eq!(*fake.statements.lock().unwrap(), 0);
}

#[tokio::test]
async fn owner_write_sql_shape_result_is_unavailable() {
    let fake = Arc::new(Fake::new("sqlshape"));
    let router = pos_owner_write_router_with_actor(
        vec![target(fake.clone() as Arc<dyn PosOwnerWriteBackend>)],
        actor_port(),
    )
    .unwrap();
    let response = router
        .oneshot(request(
            "/api/v1/holdings/acme/pos/owner-write",
            "https://acme.example.test",
            BODY,
        ))
        .await
        .unwrap();
    let (status, payload) = reply(response).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(payload["error"]["code"], json!("POS_OWNER_WRITE_EXECUTE_UNAVAILABLE"));
    assert!(payload.get("data").is_none(), "sql-keyed results must never leak");
}

#[test]
fn company_registration_bound_counts_unicode_scalars() {
    let fake: Arc<dyn PosOwnerWriteBackend> = Arc::new(Fake::new("defer"));
    assert!(pos_owner_write_company_router(vec![("é".repeat(200), fake.clone())]).is_ok());
    assert!(pos_owner_write_company_router(vec![("é".repeat(201), fake)]).is_err());
}
