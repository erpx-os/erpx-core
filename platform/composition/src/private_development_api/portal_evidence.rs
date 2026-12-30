use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::MethodRouter,
};
use erpx_files_server::public::portal_attachment_http::PortalAttachmentHttpTarget;
use erpx_platform_shared_server::public::BusinessError;
use tower::ServiceExt;

enum Variant {
    Original,
    Preview,
    Invalid,
}

pub(super) fn targets(source: &[PortalAttachmentHttpTarget]) -> Vec<PortalAttachmentHttpTarget> {
    source
        .iter()
        .map(|target| PortalAttachmentHttpTarget {
            host: target.host.clone(),
            holding_slug: target.holding_slug.clone(),
            origin: target.origin.clone(),
            backend: target.backend.clone(),
        })
        .collect()
}

pub(super) fn wrap(router: Router, evidence: MethodRouter) -> Router {
    router.layer(middleware::from_fn_with_state(evidence, dispatch))
}

async fn dispatch(State(evidence): State<MethodRouter>, request: Request, next: Next) -> Response {
    match classify(&request) {
        Some(Variant::Original) => match evidence.oneshot(request).await {
            Ok(response) => response,
            Err(infallible) => match infallible {},
        },
        Some(Variant::Invalid) => invalid(),
        _ => next.run(request).await,
    }
}

fn classify(request: &Request) -> Option<Variant> {
    if !matches!(*request.method(), Method::GET | Method::HEAD) || !evidence(request) {
        return None;
    }
    Some(match request.uri().query() {
        None | Some("") | Some("variant=preview") => Variant::Preview,
        Some("variant=original") => Variant::Original,
        Some(_) => Variant::Invalid,
    })
}

fn evidence(request: &Request) -> bool {
    let mut segments = request.uri().path().split('/');
    let Some("") = segments.next() else {
        return false;
    };
    let Some("api") = segments.next() else {
        return false;
    };
    let Some("customer-portal") = segments.next() else {
        return false;
    };
    let Some(slug) = segments.next() else {
        return false;
    };
    let Some("attachments") = segments.next() else {
        return false;
    };
    let Some("attachment-links") = segments.next() else {
        return false;
    };
    let Some(link_id) = segments.next() else {
        return false;
    };
    let Some("content") = segments.next() else {
        return false;
    };
    segments.next().is_none() && !slug.is_empty() && !link_id.is_empty()
}

fn invalid() -> Response {
    let error = BusinessError::invalid("VALIDATION_FAILED", "Invalid evidence variant selector.");
    let mut response = (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}
