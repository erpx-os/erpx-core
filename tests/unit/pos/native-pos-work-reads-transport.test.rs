//! Native POS approval-queue (`posWork`) read transport on the Rust side.
//!
//! The retained TypeScript `nativePosAll` facade sends
//! `{company, kind, values}` to
//! `POST /api/v1/companies/{company}/pos/owner-write` and binds the returned
//! owner statement on the caller's database. These tests pin the Rust
//! ingress those calls land on, without opening a socket: the company
//! router runs through tower oneshot against a recording backend that
//! returns the four approval-queue read statements. Exact request shape,
//! positional binds, private bounded responses, fail-closed configuration
//! and bounded owner-error mapping mirror
//! `tests/unit/pos/native-pos-work-reads-transport.test.ts`; the statement
//! semantics themselves are proven on PostgreSQL by
//! `tests/integration/pos/rust-pos-work-reads-postgres.test.rs`.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Request, Router, StatusCode,
    body::{Body, to_bytes},
    header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pos_server::public::actor_context::{
    PosActorContext, PosActorContextFuture, PosActorContextPort,
};
use erpx_pos_server::public::owner_writes_http::{
    POS_READPOSJOBS1_245, POS_READPOSREFUNDS3_230, PosOwnerStatement, PosOwnerWriteBackend,
    PosOwnerWriteExecuteFuture, PosOwnerWriteFuture, PosOwnerWriteRequest,
    pos_owner_write_company_router, pos_owner_write_company_router_with_actor,
};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

const KEY: &str = "pos-work-reads-0001";
const JOBS_SQL: &str = "SELECT * FROM pos_jobs WHERE company_id=? AND state='exception'";
const REFUNDS_SQL: &str = "SELECT * FROM pos_refunds WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND state='requested' AND requested_by<>?";

#[derive(Clone, Debug, PartialEq)]
struct Seen {
    company: String,
    kind: String,
    values: Vec<Value>,
    key: String,
}

#[derive(Default)]
struct Probe {
    seen: Arc<Mutex<Vec<Seen>>>,
    fail: Option<BusinessError>,
}

impl PosOwnerWriteBackend for Probe {
    fn statement<'a>(&'a self, request: PosOwnerWriteRequest<'a>) -> PosOwnerWriteFuture<'a> {
        self.seen.lock().unwrap().push(Seen {
            company: request.company.to_owned(),
            kind: request.kind.to_owned(),
            values: request.values.to_vec(),
            key: request.key.to_owned(),
        });
        let fail = self.fail.clone();
        let sql = match request.kind {
            POS_READPOSJOBS1_245 => JOBS_SQL.to_owned(),
            POS_READPOSREFUNDS3_230 => REFUNDS_SQL.to_owned(),
            kind => format!("SELECT '{kind}'"),
        };
        let values = request.values.to_vec();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            Ok(PosOwnerStatement { sql, values })
        })
    }

    fn execute_plan<'a>(
        &'a self,
        request: PosOwnerWriteRequest<'a>,
    ) -> PosOwnerWriteExecuteFuture<'a> {
        self.seen.lock().unwrap().push(Seen {
            company: request.company.to_owned(),
            kind: request.kind.to_owned(),
            values: request.values.to_vec(),
            key: request.key.to_owned(),
        });
        let fail = self.fail.clone();
        let sql = match request.kind {
            POS_READPOSJOBS1_245 => JOBS_SQL.to_owned(),
            POS_READPOSREFUNDS3_230 => REFUNDS_SQL.to_owned(),
            kind => format!("SELECT '{kind}'"),
        };
        let values = request.values.to_vec();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            Ok(Some(
                serde_json::json!({"rows": [{"sql": sql, "values": values}]}),
            ))
        })
    }
}

struct StaticActor;

impl PosActorContextPort for StaticActor {
    fn resolve<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        _headers: &'a HeaderMap,
    ) -> PosActorContextFuture<'a> {
        Box::pin(async move {
            Ok(PosActorContext::new(
                "user-1",
                "assignment-1",
                "company",
                None,
                None,
                Vec::new(),
                Vec::new(),
                false,
                false,
                false,
            ))
        })
    }
}

fn router(probe: &Arc<Probe>) -> Router {
    pos_owner_write_company_router_with_actor(
        vec![("company".to_owned(), probe.clone())],
        Arc::new(StaticActor),
    )
    .unwrap()
}

fn request(uri: &str, body: &str) -> Request {
    request_with(uri, body, Some("application/json"), Some(KEY))
}

fn request_with(uri: &str, body: &str, content_type: Option<&str>, key: Option<&str>) -> Request {
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", "127.0.0.1");
    if let Some(content_type) = content_type {
        builder = builder.header("content-type", content_type);
    }
    if let Some(key) = key {
        builder = builder.header("idempotency-key", key);
    }
    builder.body(Body::from(body.to_owned())).unwrap()
}

fn company_uri(company: &str) -> String {
    format!("/api/v1/companies/{company}/pos/owner-write")
}

async fn reply(app: &Router, request: Request) -> (StatusCode, HeaderMap, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let value = serde_json::from_slice(&bytes).unwrap();
    (status, headers, value)
}

#[test]
fn fetches_owner_statement_and_binds_values_on_the_caller_company() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let app = router(&probe);
        let body = r#"{"company":"company","kind":"pos_readposjobs1_245","values":["company"]}"#;
        let (status, headers, value) = reply(&app, request(&company_uri("company"), body)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers.get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(headers.get(header::REFERRER_POLICY).unwrap(), "no-referrer");
        assert_eq!(
            headers.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
            "nosniff"
        );
        assert_eq!(
            value,
            serde_json::json!({"data": {"rows": [{"sql": JOBS_SQL, "values": ["company"]}]}})
        );
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            [Seen {
                company: "company".to_owned(),
                kind: POS_READPOSJOBS1_245.to_owned(),
                values: vec![Value::String("company".to_owned())],
                key: KEY.to_owned(),
            }]
        );
    });
}

#[test]
fn binds_branch_scope_and_independence_filters_positionally() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let app = router(&probe);
        let body = r#"{"company":"company","kind":"pos_readposrefunds3_230","values":["company","branch","branch","bob"]}"#;
        let (status, _, value) = reply(&app, request(&company_uri("company"), body)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            value,
            serde_json::json!({
                "data": {
                    "rows": [{
                        "sql": REFUNDS_SQL,
                        "values": ["company", "branch", "branch", "bob"]
                    }]
                }
            })
        );
        let seen = probe.seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].kind, POS_READPOSREFUNDS3_230);
        assert_eq!(
            seen[0].values,
            vec![
                Value::String("company".to_owned()),
                Value::String("branch".to_owned()),
                Value::String("branch".to_owned()),
                Value::String("bob".to_owned()),
            ]
        );
    });
}

#[test]
fn fails_closed_when_unconfigured_and_rejects_invalid_requests() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let app = router(&probe);
        let jobs = r#"{"company":"company","kind":"pos_readposjobs1_245","values":["company"]}"#;

        // Unconfigured Company: no backend is ever reached.
        let (status, _, value) = reply(&app, request(&company_uri("other"), jobs)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");

        // Unknown owner kind and wrong arity fail closed at the decode gate.
        for (label, body) in [
            (
                "unknown kind",
                r#"{"company":"company","kind":"nope","values":[]}"#,
            ),
            (
                "wrong arity",
                r#"{"company":"company","kind":"pos_readposrefunds3_230","values":["company",null,null]}"#,
            ),
            ("malformed json", "{"),
            (
                "unknown field",
                r#"{"company":"company","kind":"pos_readposjobs1_245","values":["company"],"extra":1}"#,
            ),
            (
                "empty company",
                r#"{"company":"","kind":"pos_readposjobs1_245","values":["company"]}"#,
            ),
        ] {
            let (status, _, value) = reply(&app, request(&company_uri("company"), body)).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{label}");
            assert_eq!(value["error"]["code"], "POS_OWNER_WRITE_INVALID", "{label}");
        }

        // Missing Idempotency-Key and non-JSON content type are rejected
        // before any owner statement is planned.
        let (status, _, value) = reply(
            &app,
            request_with(
                &company_uri("company"),
                jobs,
                Some("application/json"),
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");

        let (status, _, value) = reply(
            &app,
            request_with(&company_uri("company"), jobs, Some("text/plain"), Some(KEY)),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "POS_OWNER_WRITE_INVALID");

        assert!(
            probe.seen.lock().unwrap().is_empty(),
            "fail-closed requests must never reach the backend"
        );
    });
}

#[test]
fn surfaces_the_bounded_owner_error() {
    sqlx::test_block_on(async {
        let failure = BusinessError::new(
            FailureKind::InvalidInput,
            "POS_OWNER_WRITE_INVALID",
            "Review the POS owner write request.",
        );
        let probe = Arc::new(Probe {
            fail: Some(failure.clone()),
            ..Probe::default()
        });
        let app = router(&probe);
        let body = r#"{"company":"company","kind":"pos_readposjobs1_245","values":["company"]}"#;
        let (status, _, value) = reply(&app, request(&company_uri("company"), body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value,
            serde_json::json!({
                "error": {"code": failure.code, "message": failure.message}
            })
        );
        assert_eq!(probe.seen.lock().unwrap().len(), 1);
    });
}

#[test]
fn router_config_rejects_duplicate_or_empty_companies() {
    let probe: Arc<dyn PosOwnerWriteBackend> = Arc::new(Probe::default());
    let duplicate = pos_owner_write_company_router(vec![
        ("company".to_owned(), probe.clone()),
        ("company".to_owned(), probe.clone()),
    ])
    .unwrap_err();
    assert_eq!(duplicate.code, "POS_OWNER_WRITE_CONFIG_INVALID");
    assert!(pos_owner_write_company_router(vec![(String::new(), probe)]).is_err());
}
