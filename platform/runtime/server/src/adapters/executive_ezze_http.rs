//! Owner-local HTTP ingress for the retained Ezze demo wrapper
//! (`POST /api/v1/holdings/{holdingSlug}/executive/ezze-demo`).
//!
//! Mirrors the retained route: application-origin pin first, then the
//! WorkContext, then the verified metrics -> narrative composition behind
//! [`ExecutiveEzzeBackend`]. The demo gate and both lowers stay native
//! composition reads; this router executes no SQL and copies no demo
//! logic. Error mapping is the retained `errorResponse` table: the
//! demo-access lower keeps its 403, every other wrapper failure collapses
//! to 500 `INTERNAL_ERROR`, and actor resolution keeps its own status.
//! The lead owns the exact-vs-`{report_id}` mount decision.
use crate::application::executive_ezze::{ExecutiveEzzeReads, EzzeFailure, execute_ezze_demo};
use crate::domain::executive_ezze::EzzeActor;
use crate::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, json, post,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub type ExecutiveEzzeFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Composition-owned WorkContext resolution plus the two envelope reads.
pub trait ExecutiveEzzeBackend: ExecutiveEzzeReads + Send + Sync {
    /// `requireWorkContext(holdingSlug)` for this request's credentials.
    fn resolve_actor<'a>(
        &'a self,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> ExecutiveEzzeFuture<'a, EzzeActor>;
}

struct ExecutiveEzzeState {
    backend: Arc<dyn ExecutiveEzzeBackend>,
    public_origin: String,
}

/// Build the owner router bound to the retained public origin pin.
pub fn executive_ezze_router(
    backend: Arc<dyn ExecutiveEzzeBackend>,
    public_origin: String,
) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/executive/ezze-demo",
            post(ezze_demo),
        )
        .with_state(Arc::new(ExecutiveEzzeState {
            backend,
            public_origin,
        }))
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(status: StatusCode, code: &str, message: &str) -> Response {
    let mut response = (
        status,
        Json(json!({"error": {"code": code, "message": message}})),
    )
        .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

async fn ezze_demo(
    State(state): State<Arc<ExecutiveEzzeState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers();
    // Retained order: the origin pin runs before the WorkContext.
    let origin_ok = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|origin| origin == state.public_origin);
    if !origin_ok {
        return error_response(
            StatusCode::FORBIDDEN,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        );
    }
    let actor = match state.backend.resolve_actor(&holding_slug, headers).await {
        Ok(actor) => actor,
        Err(error) => return error_response(status(error.kind), error.code, error.message),
    };
    match execute_ezze_demo(state.backend.as_ref(), &actor, now_ms()).await {
        Ok(demo) => {
            let mut response = (
                StatusCode::OK,
                Json(json!({"data": {"metrics": demo.metrics, "narrative": demo.narrative}})),
            )
                .into_response();
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            );
            response
        }
        Err(EzzeFailure::Lower(error)) if error.code == "EZZE_DEMO_ACCESS_REQUIRED" => {
            error_response(
                StatusCode::FORBIDDEN,
                "EZZE_DEMO_ACCESS_REQUIRED",
                "Select the Ezze Demo Owner work role.",
            )
        }
        Err(_) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL_ERROR",
            "The request could not be completed.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::executive_ezze::ExecutiveEzzeFuture;
    use crate::domain::executive_ezze::{EzzeMetrics, expected_context};
    use serde_json::Value;

    #[derive(Default)]
    struct Fake {
        resolve_error: Option<BusinessError>,
        lower_error: Option<BusinessError>,
        context_company: Option<String>,
    }

    fn actor() -> EzzeActor {
        EzzeActor {
            holding_id: "h004".into(),
            user_id: "usr_ezze_owner".into(),
            company_id: "ezze-co".into(),
            branch_id: Some("ezze-main".into()),
            department_id: None,
            scope_kind: "branch".into(),
            branch_slug: Some("main".into()),
            department_slug: None,
            assignment_id: "asg-1".into(),
            assignment_version: 7,
            revision: 11,
            role: "holding_owner".into(),
            assignment_scope: Some("branch".into()),
            modules: vec!["pos".into()],
            permissions: vec!["pos.read".into()],
            iam_present: true,
        }
    }

    fn envelope(actor: &EzzeActor, data: Value, company: Option<&str>) -> Value {
        let mut context = expected_context(actor);
        if let Some(company) = company {
            context.insert("companyId".into(), json!(company));
        }
        context.insert("modules".into(), json!(actor.modules));
        context.insert("permissions".into(), json!(actor.permissions));
        context.insert("expiresAt".into(), json!(9_999_999_999_999i64));
        json!({ "data": data, "context": context })
    }

    impl ExecutiveEzzeReads for Fake {
        fn metrics_envelope<'a>(&'a self, actor: &'a EzzeActor) -> ExecutiveEzzeFuture<'a, Value> {
            Box::pin(async move {
                if let Some(error) = &self.lower_error {
                    return Err(error.clone());
                }
                Ok(envelope(
                    actor,
                    json!({
                        "salesCount": 3, "salesMinor": 1500, "staffCount": 4,
                        "receivableCount": 1, "receivableMinor": 900, "payableCount": 2,
                        "payableMinor": 300, "updatedAt": 123,
                    }),
                    self.context_company.as_deref(),
                ))
            })
        }
        fn narrative_envelope<'a>(
            &'a self,
            actor: &'a EzzeActor,
            _metrics: &'a EzzeMetrics,
        ) -> ExecutiveEzzeFuture<'a, Value> {
            Box::pin(async move {
                Ok(envelope(
                    actor,
                    json!({"status": "generated", "content": "Busy lunch."}),
                    None,
                ))
            })
        }
    }

    impl ExecutiveEzzeBackend for Fake {
        fn resolve_actor<'a>(
            &'a self,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> ExecutiveEzzeFuture<'a, EzzeActor> {
            Box::pin(async move {
                match &self.resolve_error {
                    Some(error) => Err(error.clone()),
                    None => Ok(actor()),
                }
            })
        }
    }

    async fn start(fake: Arc<Fake>) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let router = executive_ezze_router(fake, "https://acme.example.test".to_owned());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = crate::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    async fn raw_post(addr: std::net::SocketAddr, origin: Option<&str>) -> (u16, String, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let origin_line = origin
            .map(|o| format!("Origin: {o}\r\n"))
            .unwrap_or_default();
        let raw = format!(
            "POST /api/v1/holdings/acme/executive/ezze-demo HTTP/1.1\r\nHost: 127.0.0.1\r\n{origin_line}Content-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        let parsed = serde_json::from_str(&body).unwrap_or(Value::Null);
        (status, text, parsed)
    }

    #[tokio::test]
    async fn happy_path_returns_metrics_and_narrative() {
        let (addr, server) = start(Arc::new(Fake::default())).await;
        let (status, text, body) = raw_post(addr, Some("https://acme.example.test")).await;
        assert_eq!(status, 200);
        assert!(text.to_ascii_lowercase().contains("private, no-store"));
        assert_eq!(body["data"]["metrics"]["salesCount"], json!(3));
        assert_eq!(body["data"]["metrics"]["payableMinor"], json!(300));
        assert_eq!(body["data"]["narrative"]["status"], json!("generated"));
        assert_eq!(body["data"]["narrative"]["content"], json!("Busy lunch."));
        assert!(body.get("context").is_none());
        server.abort();
    }

    #[tokio::test]
    async fn origin_pin_runs_first() {
        let (addr, server) = start(Arc::new(Fake {
            resolve_error: Some(BusinessError::new(
                FailureKind::Unauthenticated,
                "UNAUTHENTICATED",
                "Sign in to continue.",
            )),
            ..Fake::default()
        }))
        .await;
        for origin in [None, Some("https://foreign.invalid")] {
            let (status, _, body) = raw_post(addr, origin).await;
            assert_eq!(status, 403);
            assert_eq!(body["error"]["code"], json!("ORIGIN_FORBIDDEN"));
        }
        server.abort();
    }

    #[tokio::test]
    async fn retained_error_mapping() {
        // Context change: wrapper collapse to 500 INTERNAL_ERROR.
        let (addr, server) = start(Arc::new(Fake {
            context_company: Some("other-co".into()),
            ..Fake::default()
        }))
        .await;
        let (status, _, body) = raw_post(addr, Some("https://acme.example.test")).await;
        assert_eq!(status, 500);
        assert_eq!(body["error"]["code"], json!("INTERNAL_ERROR"));
        server.abort();

        // Demo-access lower: retained 403 with its mapped message.
        let (addr, server) = start(Arc::new(Fake {
            lower_error: Some(BusinessError::new(
                FailureKind::Forbidden,
                "EZZE_DEMO_ACCESS_REQUIRED",
                "Ezze demo access is required.",
            )),
            ..Fake::default()
        }))
        .await;
        let (status, _, body) = raw_post(addr, Some("https://acme.example.test")).await;
        assert_eq!(status, 403);
        assert_eq!(
            body["error"]["message"],
            json!("Select the Ezze Demo Owner work role.")
        );
        server.abort();

        // Actor resolution keeps its own status and code.
        let (addr, server) = start(Arc::new(Fake {
            resolve_error: Some(BusinessError::new(
                FailureKind::Unauthenticated,
                "UNAUTHENTICATED",
                "Sign in to continue.",
            )),
            ..Fake::default()
        }))
        .await;
        let (status, _, body) = raw_post(addr, Some("https://acme.example.test")).await;
        assert_eq!(status, 401);
        assert_eq!(body["error"]["code"], json!("UNAUTHENTICATED"));
        server.abort();
    }
}
