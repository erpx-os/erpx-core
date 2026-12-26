//! Native Quality work-context HTTP ingress (owner crate).
//!
//! Census parity: the TypeScript work-context reader
//! (`native-quality-context-read.ts`) calls exactly two families,
//! `GET .../quality/work-context/work` and
//! `GET .../quality/work-context/holds/{id}/detail-core`. Composition mounted
//! that ingress itself because session/scope verification needs identity
//! traits; the owner ports it calls (`quality_work_with_same_person`,
//! `read_quality_detail_core` + `quality_detail_core_with_same_person`, under
//! `lock_quality_read_sources`) already live in this crate. This module is
//! the crate-owned ingress for the same wire contract: exact registered
//! `(Host, holding_slug, origin)` targets, bounded headers, and a backend
//! trait that receives the raw headers. Session, Company/Branch scope and
//! purchase authority stay with the composition backend, exactly as in
//! [`super::quality_http`]; this router mints no actor or permission.
use crate::adapters::quality_http::detail_core as detail_core_json;
use crate::application::quality::{QualityDetailCore, QualityWork};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, Value,
    header, json,
    routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type QualityWorkContextFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Exact registered route families, pinned against the TypeScript reader and
/// the composition mount (`quality_work_context_read.rs`).
pub const QUALITY_WORK_CONTEXT_ROUTES: [&str; 2] = [
    "/api/v1/holdings/{holding_slug}/quality/work-context/work",
    "/api/v1/holdings/{holding_slug}/quality/work-context/holds/{id}/detail-core",
];

/// One registered Holding target. Host header, path slug and (when present)
/// Origin must all match exactly; no fallback target is made.
pub struct QualityWorkContextTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn QualityWorkContextBackend>,
}

/// Raw request facts handed to the composition backend. `id` is set only for
/// the detail-core read. Headers stay unparsed past target resolution: the
/// backend verifies the WorkContext headers inside its serializable unit.
pub struct QualityWorkContextRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: Option<&'a str>,
}

/// Composition-owned session, scope and owner-unit adapter. Each method
/// returns the typed owner payload plus the validated WorkContext snapshot
/// object the caller checks before consuming the data.
pub trait QualityWorkContextBackend: Send + Sync {
    fn work<'a>(
        &'a self,
        request: QualityWorkContextRequest<'a>,
    ) -> QualityWorkContextFuture<'a, (QualityWork, Value)>;
    fn detail_core<'a>(
        &'a self,
        request: QualityWorkContextRequest<'a>,
    ) -> QualityWorkContextFuture<'a, (QualityDetailCore, Value)>;
}

struct QualityWorkContextState {
    targets: BTreeMap<(String, String), QualityWorkContextTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "QUALITY_WORK_CONTEXT_REQUEST_INVALID",
        "Use one bounded Quality work-context read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "QUALITY_WORK_CONTEXT_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "QUALITY_WORK_CONTEXT_UNAVAILABLE",
        "The native Quality work-context reader is unavailable.",
    )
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

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}

fn bounded(body: Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}

fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value.bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.bytes().any(|byte| matches!(byte, b'\x00'..=b'\x1f' | b'\x7f'))
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host.bytes().any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

impl QualityWorkContextState {
    fn with_targets(
        targets: Vec<QualityWorkContextTarget>,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || !valid_slug(&target.holding_slug)
                || !valid_origin(&target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(configuration_invalid());
            }
        }
        if configured.is_empty() {
            return Err(configuration_invalid());
        }
        Ok(Self { targets: configured })
    }

    fn resolve<'a>(
        &'a self,
        headers: &'a HeaderMap,
        slug: &str,
    ) -> Result<(&'a QualityWorkContextTarget, String), BusinessError> {
        if !valid_slug(slug) {
            return Err(malformed());
        }
        let host = unique_header(headers, header::HOST.as_str())?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), slug.to_owned()))
            .ok_or_else(missing)?;
        if unique_header(headers, header::ORIGIN.as_str())?
            .is_some_and(|origin| origin != target.origin)
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        Ok((target, host.to_owned()))
    }

    async fn work_inner<'a>(
        &'a self,
        headers: &'a HeaderMap,
        slug: &'a str,
    ) -> Result<Value, BusinessError> {
        let (target, host) = self.resolve(headers, slug)?;
        let (work, context) = target
            .backend
            .work(QualityWorkContextRequest {
                host: &host,
                holding_slug: slug,
                headers,
                id: None,
            })
            .await?;
        let items = serde_json::to_value(&work.items).map_err(|_| unavailable())?;
        Ok(json!({"data": {"items": items}, "context": context}))
    }

    async fn detail_core_inner<'a>(
        &'a self,
        headers: &'a HeaderMap,
        slug: &'a str,
        id: &'a str,
    ) -> Result<Value, BusinessError> {
        if !valid_id(id) {
            return Err(malformed());
        }
        let (target, host) = self.resolve(headers, slug)?;
        let (core, context) = target
            .backend
            .detail_core(QualityWorkContextRequest {
                host: &host,
                holding_slug: slug,
                headers,
                id: Some(id),
            })
            .await?;
        let mut value = detail_core_json(&core);
        value["context"] = context;
        Ok(value)
    }

    async fn work_response(&self, headers: &HeaderMap, slug: &str) -> Response {
        match self.work_inner(headers, slug).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn detail_core_response(
        &self,
        headers: &HeaderMap,
        slug: &str,
        id: &str,
    ) -> Response {
        match self.detail_core_inner(headers, slug, id).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }
}

/// Build the private GET router for the exact registered Holding targets.
pub fn quality_work_context_router(
    targets: Vec<QualityWorkContextTarget>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(QUALITY_WORK_CONTEXT_ROUTES[0], get(work_handler))
        .route(QUALITY_WORK_CONTEXT_ROUTES[1], get(detail_core_handler))
        .with_state(Arc::new(QualityWorkContextState::with_targets(targets)?)))
}

async fn work_handler(
    State(state): State<Arc<QualityWorkContextState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    state.work_response(request.headers(), &slug).await
}

async fn detail_core_handler(
    State(state): State<Arc<QualityWorkContextState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    state.detail_core_response(request.headers(), &slug, &id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::quality::{
        QualityHold, QualityHoldProduct, QualityHoldView, QualityWorkItem, QualityWorkSource,
    };
    use crate::domain::quality::{HoldStatus, InspectionResult, QualityDecision};
    use erpx_platform_runtime_server::public::http_support::body::to_bytes;
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = Box::pin(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn hold() -> QualityHold {
        QualityHold {
            id: "hold-a".into(), company_id: "company".into(), branch_id: "branch".into(),
            warehouse_id: "warehouse".into(), product_id: "product".into(), lot_id: None,
            reason: "Damaged packaging requires independent review".into(),
            due_date: "2026-11-10".into(), status: HoldStatus::AwaitingRelease,
            created_by: "maker".into(), last_inspector: Some("inspector".into()),
            last_result: Some(InspectionResult::Pass), released_by: None, release_reason: None,
            released_at: None, version: 2, created_at: 0, updated_at: 0, spec_id: None,
            spec_version: None, quantity_scope: "whole".into(), held_quantity_milli: None,
            source_type: None, source_id: None, cancel_requested_by: None, cancel_reason: None,
            cancelled_by: None, cancelled_at: None, disposition_kind: None,
            disposition_reason: None, disposition_requested_by: None, disposition_count_id: None,
            disposition_quantity_milli: None, disposed_by: None, disposed_at: None,
            inspection_count: 1,
        }
    }

    fn core() -> QualityDetailCore {
        QualityDetailCore {
            hold: QualityHoldView {
                hold: hold(),
                product: QualityHoldProduct {
                    product_name: "Quality product".into(), product_unit: "each".into(),
                    tracking_mode: "none".into(), warehouse_name: "Quality warehouse".into(),
                    lot_code: None, serial_number: None, expiry_date: None, eligible_count: 1,
                },
                decision: QualityDecision {
                    can_inspect: false, can_release: true, can_cancel: false,
                    can_review_cancellation: false, can_disposition: false,
                },
                next_action: "Approve release of the passing inspection",
            },
            inspections: Vec::new(), measurements: Vec::new(), dispositions: Vec::new(),
            spec_metrics: Vec::new(), alerts: Vec::new(),
        }
    }

    struct Fake {
        fails: bool,
    }

    impl QualityWorkContextBackend for Fake {
        fn work<'a>(
            &'a self,
            _request: QualityWorkContextRequest<'a>,
        ) -> QualityWorkContextFuture<'a, (QualityWork, Value)> {
            Box::pin(async move {
                if self.fails {
                    return Err(unavailable());
                }
                Ok((
                    QualityWork {
                        items: vec![QualityWorkItem {
                            id: "hold-a".into(), kind: "quality_hold",
                            source: QualityWorkSource {
                                kind: "quality_hold", id: "hold-a".into(),
                                href: "/quality/hold-a".into(), label: "Quality hold", version: 2,
                            },
                            action_kind: "release", title: "Release hold".into(),
                            detail: "Passing inspection".into(), href: "/quality/hold-a".into(),
                            status: "awaiting_release", updated_at: 0, queue: "quality",
                            can_act: true, due_at: None, responsible_queue: "quality",
                            next_action: "release", blocker: None, relationships: Vec::new(),
                        }],
                    },
                    json!({"companyId": "company"}),
                ))
            })
        }

        fn detail_core<'a>(
            &'a self,
            _request: QualityWorkContextRequest<'a>,
        ) -> QualityWorkContextFuture<'a, (QualityDetailCore, Value)> {
            Box::pin(async move {
                if self.fails {
                    return Err(unavailable());
                }
                Ok((core(), json!({"companyId": "company"})))
            })
        }
    }

    fn target(fails: bool) -> QualityWorkContextTarget {
        QualityWorkContextTarget {
            host: "acme.example.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.com".into(),
            backend: Arc::new(Fake { fails }),
        }
    }

    fn state(fails: bool) -> QualityWorkContextState {
        QualityWorkContextState::with_targets(vec![target(fails)]).unwrap()
    }

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "acme.example.com".parse().unwrap());
        headers
    }

    #[test]
    fn census_routes_match_the_typescript_reader_families() {
        assert_eq!(
            QUALITY_WORK_CONTEXT_ROUTES,
            [
                "/api/v1/holdings/{holding_slug}/quality/work-context/work",
                "/api/v1/holdings/{holding_slug}/quality/work-context/holds/{id}/detail-core",
            ]
        );
        assert!(quality_work_context_router(vec![target(false)]).is_ok());
    }

    #[test]
    fn configuration_rejects_bad_duplicate_and_empty_targets() {
        assert!(QualityWorkContextState::with_targets(vec![]).is_err());
        let mut bad_origin = target(false);
        bad_origin.origin = "acme.example.com".into();
        assert!(QualityWorkContextState::with_targets(vec![bad_origin]).is_err());
        assert!(QualityWorkContextState::with_targets(vec![target(false), target(false)]).is_err());
    }

    #[test]
    fn work_returns_items_beside_the_context_snapshot() {
        let response = block_on(state(false).work_response(&headers(), "acme"));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "private, no-store");
        let bytes = block_on(to_bytes(response.into_body(), 1 << 20)).unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["data"]["items"][0]["id"], "hold-a");
        assert_eq!(value["data"]["items"][0]["type"], "quality_hold");
        assert_eq!(value["context"]["companyId"], "company");
    }

    #[test]
    fn detail_core_returns_paged_history_beside_the_context_snapshot() {
        let response = block_on(state(false).detail_core_response(&headers(), "acme", "hold-a"));
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = block_on(to_bytes(response.into_body(), 1 << 20)).unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["data"]["hold"]["id"], "hold-a");
        assert_eq!(value["data"]["cancellationHistory"], "paged");
        assert_eq!(value["context"]["companyId"], "company");
    }

    #[test]
    fn unregistered_targets_are_not_found_and_bad_requests_are_rejected() {
        let state = state(false);
        assert_eq!(
            block_on(state.work_response(&headers(), "other")).status(),
            StatusCode::NOT_FOUND
        );
        let mut north = headers();
        north.insert(header::HOST, "north.example.com".parse().unwrap());
        assert_eq!(
            block_on(state.work_response(&north, "acme")).status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            block_on(state.work_response(&headers(), "Bad Slug")).status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            block_on(state.detail_core_response(&headers(), "acme", "bad\u{1}id")).status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let mut evil = headers();
        evil.insert(header::ORIGIN, "https://evil.example.com".parse().unwrap());
        assert_eq!(
            block_on(state.work_response(&evil, "acme")).status(),
            StatusCode::FORBIDDEN
        );
    }

    #[test]
    fn hold_id_bounds_count_unicode_scalars() {
        assert!(valid_id(&"ก".repeat(200)));
        assert!(valid_id(&"😀".repeat(200)));
        assert!(!valid_id(&"ก".repeat(201)));
        assert!(!valid_id(&"😀".repeat(201)));
    }

    #[test]
    fn backend_failure_surfaces_as_service_unavailable() {
        let response = block_on(state(true).work_response(&headers(), "acme"));
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = block_on(to_bytes(response.into_body(), 1 << 20)).unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["error"]["code"], "QUALITY_WORK_CONTEXT_UNAVAILABLE");
    }
}
