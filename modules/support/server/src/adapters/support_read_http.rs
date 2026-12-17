//! Native Support read HTTP ingress (ticket, incidents, sessions, evidence).
//!
//! Transport facts only: registered Host/Holding targets, bounded `id` /
//! `orderId` selectors and business-error mapping. Account proof, selected
//! Support scope, purchase gates and the serializable owner transaction
//! belong to the composition backend, which must implement
//! [`SupportReadHttpBackend`] over the owner SQL reads in
//! `support_ticket_read`. No SQL or composition import lives here. The SLA
//! workspace family is served by `sla_workspace_http` and is not repeated.
use crate::adapters::support_http::{
    SupportHttpFuture, SupportHttpTargetSpec, configure_targets, error_response, missing, ok,
    selected_target,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Request, Response, Router, State, routing::get, serde_json::Value,
};
use erpx_platform_shared_server::public::BusinessError;
use std::{collections::BTreeMap, sync::Arc};

pub struct SupportReadHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned Account/scope/purchase/transaction adapter. Each method
/// returns the complete payload for its surface, produced by the owner SQL
/// reads behind the composition service.
pub trait SupportReadHttpBackend: Send + Sync {
    fn ticket_workspace<'a>(
        &'a self,
        request: SupportReadHttpRequest<'a>,
    ) -> SupportHttpFuture<'a, Value>;
    fn ticket_detail<'a>(
        &'a self,
        request: SupportReadHttpRequest<'a>,
        id: &'a str,
    ) -> SupportHttpFuture<'a, Value>;
    fn ticket_recipients<'a>(
        &'a self,
        request: SupportReadHttpRequest<'a>,
        order_id: &'a str,
    ) -> SupportHttpFuture<'a, Value>;
    fn incident_workspace<'a>(
        &'a self,
        request: SupportReadHttpRequest<'a>,
    ) -> SupportHttpFuture<'a, Value>;
    fn incident_detail<'a>(
        &'a self,
        request: SupportReadHttpRequest<'a>,
        id: &'a str,
    ) -> SupportHttpFuture<'a, Value>;
    fn session_workspace<'a>(
        &'a self,
        request: SupportReadHttpRequest<'a>,
    ) -> SupportHttpFuture<'a, Value>;
    fn session_detail<'a>(
        &'a self,
        request: SupportReadHttpRequest<'a>,
        id: &'a str,
    ) -> SupportHttpFuture<'a, Value>;
    fn evidence<'a>(
        &'a self,
        request: SupportReadHttpRequest<'a>,
        id: &'a str,
    ) -> SupportHttpFuture<'a, Value>;
}

pub struct SupportReadHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn SupportReadHttpBackend>,
}

impl SupportHttpTargetSpec for SupportReadHttpTarget {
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

struct SupportReadHttpState {
    targets: BTreeMap<(String, String), SupportReadHttpTarget>,
}

pub fn support_read_http_router(
    targets: Vec<SupportReadHttpTarget>,
) -> Result<Router, BusinessError> {
    let configured = configure_targets(targets, "SUPPORT_READ_HTTP_CONFIGURATION_INVALID")?;
    Ok(Router::new()
        .route("/api/v1/holdings/{holding_slug}/support", get(ticket))
        .route(
            "/api/v1/holdings/{holding_slug}/support/incidents",
            get(incidents),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/support/sessions",
            get(sessions),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/support/evidence",
            get(evidence),
        )
        .with_state(Arc::new(SupportReadHttpState {
            targets: configured,
        })))
}

#[derive(Default)]
struct ReadSelectors {
    id: Option<String>,
    order_id: Option<String>,
}

fn selector_invalid() -> BusinessError {
    BusinessError::invalid(
        "SUPPORT_READ_SELECTOR_INVALID",
        "Use the current Support record selector.",
    )
}

/// Parse only `id` / `orderId` (also spelled `order_id` by the Dioxus
/// Support port), each at most once, bounded like the other owner-local
/// read routers. Unknown or duplicated keys hide the route.
fn parse_selectors(raw: Option<&str>) -> Result<ReadSelectors, BusinessError> {
    let mut selectors = ReadSelectors::default();
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return Ok(selectors);
    };
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(missing)?;
        let slot = match key {
            "id" => &mut selectors.id,
            "orderId" | "order_id" => &mut selectors.order_id,
            _ => return Err(missing()),
        };
        if slot.is_some()
            || value.is_empty()
            || value.chars().count() > 180
            || value
                .bytes()
                .any(|byte| byte.is_ascii_control() || matches!(byte, b'%' | b'+' | b' '))
        {
            return Err(selector_invalid());
        }
        *slot = Some(value.to_owned());
    }
    Ok(selectors)
}

fn read_request<'a>(target: &'a SupportReadHttpTarget, headers: &'a HeaderMap) -> SupportReadHttpRequest<'a> {
    SupportReadHttpRequest {
        host: &target.host,
        holding_slug: &target.holding_slug,
        headers,
    }
}

async fn ticket(
    State(state): State<Arc<SupportReadHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let target = match selected_target(&state.targets, request.headers(), &slug) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    let selectors = match parse_selectors(request.uri().query()) {
        Ok(selectors) => selectors,
        Err(error) => return error_response(error),
    };
    let input = read_request(target, request.headers());
    let result = if let Some(id) = selectors.id.as_deref() {
        target.backend.ticket_detail(input, id).await
    } else if let Some(order_id) = selectors.order_id.as_deref() {
        target.backend.ticket_recipients(input, order_id).await
    } else {
        target.backend.ticket_workspace(input).await
    };
    respond(result)
}

async fn incidents(
    State(state): State<Arc<SupportReadHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let target = match selected_target(&state.targets, request.headers(), &slug) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    let selectors = match parse_selectors(request.uri().query()) {
        Ok(selectors) => selectors,
        Err(error) => return error_response(error),
    };
    let input = read_request(target, request.headers());
    let result = if let Some(id) = selectors.id.as_deref() {
        target.backend.incident_detail(input, id).await
    } else {
        target.backend.incident_workspace(input).await
    };
    respond(result)
}

async fn sessions(
    State(state): State<Arc<SupportReadHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let target = match selected_target(&state.targets, request.headers(), &slug) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    let selectors = match parse_selectors(request.uri().query()) {
        Ok(selectors) => selectors,
        Err(error) => return error_response(error),
    };
    let input = read_request(target, request.headers());
    let result = if let Some(id) = selectors.id.as_deref() {
        target.backend.session_detail(input, id).await
    } else {
        target.backend.session_workspace(input).await
    };
    respond(result)
}

async fn evidence(
    State(state): State<Arc<SupportReadHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let target = match selected_target(&state.targets, request.headers(), &slug) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    let selectors = match parse_selectors(request.uri().query()) {
        Ok(selectors) => selectors,
        Err(error) => return error_response(error),
    };
    let Some(id) = selectors.id.as_deref() else {
        return error_response(BusinessError::invalid(
            "SUPPORT_EVIDENCE_SELECTOR_REQUIRED",
            "Provide the current Support ticket.",
        ));
    };
    let input = read_request(target, request.headers());
    respond(target.backend.evidence(input, id).await)
}

fn respond(result: Result<Value, BusinessError>) -> Response {
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::support_http::block_on;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    #[derive(Default)]
    struct Backend {
        calls: AtomicUsize,
        seen: Mutex<Vec<String>>,
    }

    impl Backend {
        fn record(&self, label: &str) -> SupportHttpFuture<'_, Value> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.seen.lock().unwrap().push(label.to_owned());
            let label = label.to_owned();
            Box::pin(async move { Ok(serde_json::json!({"surface": label})) })
        }
    }

    impl SupportReadHttpBackend for Backend {
        fn ticket_workspace<'a>(&'a self, _r: SupportReadHttpRequest<'a>) -> SupportHttpFuture<'a, Value> {
            self.record("ticket-workspace")
        }
        fn ticket_detail<'a>(&'a self, _r: SupportReadHttpRequest<'a>, id: &'a str) -> SupportHttpFuture<'a, Value> {
            let label = format!("ticket-detail:{id}");
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.seen.lock().unwrap().push(label.clone());
            Box::pin(async move { Ok(serde_json::json!({"surface": label})) })
        }
        fn ticket_recipients<'a>(&'a self, _r: SupportReadHttpRequest<'a>, order_id: &'a str) -> SupportHttpFuture<'a, Value> {
            let label = format!("ticket-recipients:{order_id}");
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.seen.lock().unwrap().push(label.clone());
            Box::pin(async move { Ok(serde_json::json!({"surface": label})) })
        }
        fn incident_workspace<'a>(&'a self, _r: SupportReadHttpRequest<'a>) -> SupportHttpFuture<'a, Value> {
            self.record("incident-workspace")
        }
        fn incident_detail<'a>(&'a self, _r: SupportReadHttpRequest<'a>, id: &'a str) -> SupportHttpFuture<'a, Value> {
            let label = format!("incident-detail:{id}");
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.seen.lock().unwrap().push(label.clone());
            Box::pin(async move { Ok(serde_json::json!({"surface": label})) })
        }
        fn session_workspace<'a>(&'a self, _r: SupportReadHttpRequest<'a>) -> SupportHttpFuture<'a, Value> {
            self.record("session-workspace")
        }
        fn session_detail<'a>(&'a self, _r: SupportReadHttpRequest<'a>, id: &'a str) -> SupportHttpFuture<'a, Value> {
            let label = format!("session-detail:{id}");
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.seen.lock().unwrap().push(label.clone());
            Box::pin(async move { Ok(serde_json::json!({"surface": label})) })
        }
        fn evidence<'a>(&'a self, _r: SupportReadHttpRequest<'a>, id: &'a str) -> SupportHttpFuture<'a, Value> {
            let label = format!("evidence:{id}");
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.seen.lock().unwrap().push(label.clone());
            Box::pin(async move { Ok(serde_json::json!({"surface": label})) })
        }
    }

    fn target(backend: Arc<Backend>) -> SupportReadHttpTarget {
        SupportReadHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    fn state(backend: Arc<Backend>) -> Arc<SupportReadHttpState> {
        let target = target(backend);
        Arc::new(SupportReadHttpState {
            targets: BTreeMap::from([((target.host.clone(), target.holding_slug.clone()), target)]),
        })
    }

    fn get(uri: &str) -> Request {
        Request::builder()
            .uri(uri)
            .header("host", "acme.example.test")
            .body(Body::empty())
            .unwrap()
    }

    fn seen(backend: &Backend) -> Vec<String> {
        backend.seen.lock().unwrap().clone()
    }

    #[test]
    fn ticket_surfaces_dispatch_by_selector() {
        let backend = Arc::new(Backend::default());
        let state = state(backend.clone());
        for uri in [
            "/support",
            "/support?id=ticket-1",
            "/support?orderId=order-9",
            "/support?order_id=order-9",
            "/support?id=ticket-1&orderId=order-9",
        ] {
            let response = block_on(ticket(
                State(state.clone()),
                Path("acme".into()),
                get(uri),
            ));
            assert_eq!(response.status(), 200, "{uri}");
        }
        assert_eq!(
            seen(&backend),
            [
                "ticket-workspace",
                "ticket-detail:ticket-1",
                "ticket-recipients:order-9",
                "ticket-recipients:order-9",
                "ticket-detail:ticket-1",
            ]
        );
    }

    #[test]
    fn incident_and_session_surfaces_dispatch_by_selector() {
        let backend = Arc::new(Backend::default());
        let state = state(backend.clone());
        for (handler, uri) in [
            ("incidents", "/support/incidents"),
            ("incidents", "/support/incidents?id=incident-1"),
            ("sessions", "/support/sessions"),
            ("sessions", "/support/sessions?id=session-1"),
        ] {
            let path = Path("acme".into());
            let response = match handler {
                "incidents" => block_on(incidents(State(state.clone()), path, get(uri))),
                _ => block_on(sessions(State(state.clone()), path, get(uri))),
            };
            assert_eq!(response.status(), 200, "{uri}");
        }
        assert_eq!(
            seen(&backend),
            [
                "incident-workspace",
                "incident-detail:incident-1",
                "session-workspace",
                "session-detail:session-1",
            ]
        );
    }

    #[test]
    fn evidence_requires_a_ticket_selector() {
        let backend = Arc::new(Backend::default());
        let state = state(backend.clone());
        let response = block_on(evidence(
            State(state.clone()),
            Path("acme".into()),
            get("/support/evidence"),
        ));
        assert_eq!(response.status(), 422);
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
        let response = block_on(evidence(
            State(state),
            Path("acme".into()),
            get("/support/evidence?id=ticket-1"),
        ));
        assert_eq!(response.status(), 200);
        assert_eq!(seen(&backend), ["evidence:ticket-1"]);
    }

    #[test]
    fn selectors_are_bounded_and_unambiguous() {
        let backend = Arc::new(Backend::default());
        let state = state(backend.clone());
        for (uri, status) in [
            ("/support?id=", 422),
            ("/support?id=a&id=b", 422),
            ("/support?orderId=a&order_id=b", 422),
            ("/support?order_id=a&order_id=b", 422),
            ("/support?expand=all", 404),
            ("/support?id=a%20b", 422),
        ] {
            let response = block_on(ticket(
                State(state.clone()),
                Path("acme".into()),
                get(uri),
            ));
            assert_eq!(response.status(), status, "{uri}");
        }
        let long = format!("/support?id={}", "a".repeat(181));
        let response = block_on(ticket(
            State(state.clone()),
            Path("acme".into()),
            get(&long),
        ));
        assert_eq!(response.status(), 422);
        let response = block_on(ticket(
            State(state),
            Path("other".into()),
            get("/support"),
        ));
        assert_eq!(response.status(), 404);
        assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn duplicate_targets_are_rejected() {
        let backend = Arc::new(Backend::default());
        let error = match support_read_http_router(vec![target(backend.clone()), target(backend)]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(error.code, "SUPPORT_READ_HTTP_CONFIGURATION_INVALID");
    }

    #[test]
    fn selector_bounds_count_unicode_scalars() {
        assert!(parse_selectors(Some(&format!("id={}", "ก".repeat(180))))
            .unwrap()
            .id
            .is_some());
        assert!(parse_selectors(Some(&format!("id={}", "😀".repeat(181)))).is_err());
    }
}
