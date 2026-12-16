//! Native Support SLA workspace HTTP ingress.
//!
//! Transport facts only: registered Host/Holding targets, no-selector GET and
//! business-error mapping. Account proof, selected Support scope, `support.sla`
//! purchase gates and the serializable owner transaction belong to the
//! composition backend. No SQL or composition import lives here.
use crate::adapters::support_http::{
    SupportHttpFuture, SupportHttpTargetSpec, configure_targets, error_response, no_query, ok,
    selected_target,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Request, Response, Router, State, routing::get, serde_json::Value,
};
use erpx_platform_shared_server::public::BusinessError;
use std::{collections::BTreeMap, sync::Arc};

pub struct SlaWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned session/scope/transaction adapter. The returned value is
/// the complete SLA workspace payload, produced by the owner SQL adapter.
pub trait SlaWorkspaceHttpBackend: Send + Sync {
    fn workspace<'a>(&'a self, request: SlaWorkspaceHttpRequest<'a>)
        -> SupportHttpFuture<'a, Value>;
}

pub struct SlaWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn SlaWorkspaceHttpBackend>,
}

impl SupportHttpTargetSpec for SlaWorkspaceHttpTarget {
    fn host(&self) -> &str {
        &self.host
    }
    fn holding_slug(&self) -> &str {
        &self.holding_slug
    }
    fn origin(&self) -> &str {
        &self.origin
    }
}

struct SlaWorkspaceHttpState {
    targets: BTreeMap<(String, String), SlaWorkspaceHttpTarget>,
}

/// Router for `GET /api/v1/holdings/{holding_slug}/support/sla`. Composition
/// mounts this on the private native listener; the public Next route is retired
/// only after the browser reaches this handler directly.
pub fn sla_workspace_http_router(
    targets: Vec<SlaWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    let configured = configure_targets(targets, "SUPPORT_SLA_HTTP_CONFIGURATION_INVALID")?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/support/sla",
            get(workspace),
        )
        .with_state(Arc::new(SlaWorkspaceHttpState {
            targets: configured,
        })))
}

async fn workspace(
    State(state): State<Arc<SlaWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let target = match selected_target(&state.targets, request.headers(), &slug) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    if let Err(error) = no_query(request.uri().query()) {
        return error_response(error);
    }
    match target
        .backend
        .workspace(SlaWorkspaceHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: request.headers(),
        })
        .await
    {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::support_http::block_on;
    use erpx_platform_runtime_server::public::http_support::body::{Body, to_bytes};
    use erpx_platform_shared_server::public::FailureKind;
    use std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    #[derive(Default)]
    struct Backend {
        calls: AtomicUsize,
        error: Mutex<Option<BusinessError>>,
    }

    impl SlaWorkspaceHttpBackend for Backend {
        fn workspace<'a>(
            &'a self,
            _request: SlaWorkspaceHttpRequest<'a>,
        ) -> SupportHttpFuture<'a, Value> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let error = self.error.lock().unwrap().clone();
            Box::pin(async move {
                match error {
                    Some(error) => Err(error),
                    None => Ok(serde_json::json!({"alerts":[],"items":[],"canManage":true})),
                }
            })
        }
    }

    fn state(backend: Arc<Backend>) -> Arc<SlaWorkspaceHttpState> {
        Arc::new(SlaWorkspaceHttpState {
            targets: BTreeMap::from([(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                SlaWorkspaceHttpTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend,
                },
            )]),
        })
    }

    fn get(uri: &str) -> Request {
        Request::builder()
            .uri(uri)
            .header("host", "acme.example.test")
            .body(Body::empty())
            .unwrap()
    }

    fn assert_exact_body(response: Response, expected: Value) {
        let bytes = block_on(to_bytes(response.into_body(), 65_536)).unwrap();
        assert_eq!(bytes, serde_json::to_vec(&expected).unwrap());
    }

    fn error_body(code: &str, message: &str) -> Value {
        serde_json::json!({"error": {"code": code, "message": message}})
    }

    #[test]
    fn sla_workspace_is_a_no_selector_read() {
        let backend = Arc::new(Backend::default());
        let state = state(backend.clone());
        let response = block_on(workspace(
            State(state.clone()),
            Path("acme".into()),
            get("/support/sla?ticketId=ticket-1"),
        ));
        assert_eq!(response.status(), 422);
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
        let response = block_on(workspace(
            State(state),
            Path("acme".into()),
            get("/support/sla"),
        ));
        assert_eq!(response.status(), 200);
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn success_body_and_headers_are_exact() {
        let backend = Arc::new(Backend::default());
        let state = state(backend.clone());
        let response = block_on(workspace(
            State(state),
            Path("acme".into()),
            get("/support/sla"),
        ));
        assert_eq!(response.status(), 200);
        assert_eq!(
            response.headers().get("cache-control").unwrap(),
            "private, no-store"
        );
        assert_eq!(response.headers().get("referrer-policy").unwrap(), "no-referrer");
        assert_eq!(
            response.headers().get("x-content-type-options").unwrap(),
            "nosniff"
        );
        assert_exact_body(
            response,
            serde_json::json!({"data": {"alerts": [], "items": [], "canManage": true}}),
        );
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn query_and_unknown_target_error_bodies_are_exact() {
        let backend = Arc::new(Backend::default());
        let state = state(backend.clone());
        let response = block_on(workspace(
            State(state.clone()),
            Path("acme".into()),
            get("/support/sla?ticketId=ticket-1"),
        ));
        assert_eq!(response.status(), 422);
        assert_exact_body(
            response,
            error_body("VALIDATION_FAILED", "Provide a valid Support request."),
        );
        let response = block_on(workspace(
            State(state),
            Path("other".into()),
            get("/support/sla"),
        ));
        assert_eq!(response.status(), 404);
        assert_exact_body(response, error_body("NOT_FOUND", "Not found."));
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn backend_error_bodies_are_exact() {
        let backend = Arc::new(Backend::default());
        let state = state(backend.clone());
        for (kind, status, code, message) in [
            (
                FailureKind::Forbidden,
                403,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ),
            (
                FailureKind::Unauthenticated,
                401,
                "UNAUTHENTICATED",
                "Sign in again.",
            ),
            (
                FailureKind::Unavailable,
                503,
                "SUPPORT_SLA_UNAVAILABLE",
                "The Support SLA workspace is unavailable.",
            ),
            (
                FailureKind::InvalidInput,
                422,
                "SUPPORT_SLA_INPUT_INVALID",
                "Provide a valid SLA action.",
            ),
            (
                FailureKind::NotFound,
                404,
                "NOT_FOUND",
                "Not found.",
            ),
            (
                FailureKind::Conflict,
                409,
                "SUPPORT_SLA_CONFLICT",
                "Reload the Support SLA workspace.",
            ),
        ] {
            *backend.error.lock().unwrap() =
                Some(BusinessError::new(kind, code, message));
            let response = block_on(workspace(
                State(state.clone()),
                Path("acme".into()),
                get("/support/sla"),
            ));
            assert_eq!(response.status(), status, "{code}");
            assert_exact_body(response, error_body(code, message));
        }
        assert_eq!(backend.calls.load(Ordering::SeqCst), 6);
    }

    #[test]
    fn missing_and_duplicate_host_bodies_are_exact() {
        let backend = Arc::new(Backend::default());
        let state = state(backend.clone());
        let no_host = Request::builder()
            .uri("/support/sla")
            .body(Body::empty())
            .unwrap();
        let response = block_on(workspace(State(state.clone()), Path("acme".into()), no_host));
        assert_eq!(response.status(), 404);
        assert_exact_body(response, error_body("NOT_FOUND", "Not found."));
        let duplicate_host = Request::builder()
            .uri("/support/sla")
            .header("host", "acme.example.test")
            .header("host", "acme.example.test")
            .body(Body::empty())
            .unwrap();
        let response = block_on(workspace(
            State(state),
            Path("acme".into()),
            duplicate_host,
        ));
        assert_eq!(response.status(), 422);
        assert_exact_body(
            response,
            error_body(
                "SUPPORT_REQUEST_INVALID",
                "Use one unambiguous request header value.",
            ),
        );
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn empty_query_and_unknown_target_with_query_are_exact() {
        let backend = Arc::new(Backend::default());
        let state = state(backend.clone());
        let response = block_on(workspace(
            State(state.clone()),
            Path("acme".into()),
            get("/support/sla?"),
        ));
        assert_eq!(response.status(), 200);
        assert_exact_body(
            response,
            serde_json::json!({"data": {"alerts": [], "items": [], "canManage": true}}),
        );
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1);
        let response = block_on(workspace(
            State(state),
            Path("other".into()),
            get("/support/sla?ticketId=ticket-1"),
        ));
        assert_eq!(response.status(), 404);
        assert_exact_body(response, error_body("NOT_FOUND", "Not found."));
        assert_eq!(backend.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn target_config_is_distinct_and_authoritative() {
        let target = SlaWorkspaceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Backend::default()),
        };
        assert!(sla_workspace_http_router(vec![target]).is_ok());
        let bad = SlaWorkspaceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "http://acme.example.test".into(),
            backend: Arc::new(Backend::default()),
        };
        let error = match sla_workspace_http_router(vec![bad]) {
            Ok(_) => panic!("http origin accepted"),
            Err(error) => error,
        };
        assert_eq!(error.code, "SUPPORT_SLA_HTTP_CONFIGURATION_INVALID");
        let backend = Arc::new(Backend::default());
        let first = SlaWorkspaceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        let second = SlaWorkspaceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        };
        let error = match sla_workspace_http_router(vec![first, second]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(error.code, "SUPPORT_SLA_HTTP_CONFIGURATION_INVALID");
    }
}
