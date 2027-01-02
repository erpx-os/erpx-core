//! Owner-local axum ingress for the native POS checkout-return page.
//!
//! Presentation only, matching the retained TypeScript GET: no query string,
//! callback flag or customer identity establishes payment; the cashier polls
//! the actual native provider source. The page carries no owner read, so this
//! module owns no SQL. Only registered `(host, holding_slug)` targets serve
//! the page; every other request fails closed with `NOT_FOUND`.

use erpx_platform_runtime_server::public::http_support::{
    body::Body, header, routing::get, serde_json, IntoResponse, Json, Path, Request, Response,
    Router, State, StatusCode,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeSet;
use std::sync::Arc;

pub const CHECKOUT_RETURN_PATH: &str = "/api/v1/holdings/{holding_slug}/pos/checkout/return";

/// Byte-identical to the retained TypeScript checkout-return body.
pub const CHECKOUT_RETURN_HTML: &str = "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Payment update</title><body><main><h1>Payment update</h1><p>You can return to your cashier. They will confirm the payment with Stripe and give you a receipt.</p><p>If you cancelled checkout, tell your cashier before trying another payment.</p></main></body></html>";

/// Byte-identical to the retained TypeScript content-security-policy.
pub const RETURN_CSP: &str = "default-src 'none'; frame-ancestors 'none'; base-uri 'none'";

const RETURN_CONTENT_TYPE: &str = "text/html; charset=utf-8";

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "POS_CHECKOUT_RETURN_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckoutReturnTarget {
    pub host: String,
    pub holding_slug: String,
}

struct ReturnState {
    targets: BTreeSet<(String, String)>,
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
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn configure(targets: Vec<CheckoutReturnTarget>) -> Result<ReturnState, BusinessError> {
    let mut configured = BTreeSet::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !configured.insert((target.host, target.holding_slug))
        {
            return Err(invalid());
        }
    }
    if configured.is_empty() {
        return Err(invalid());
    }
    Ok(ReturnState {
        targets: configured,
    })
}

fn page() -> Response {
    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, RETURN_CONTENT_TYPE)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::CONTENT_SECURITY_POLICY, RETURN_CSP)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(Body::from(CHECKOUT_RETURN_HTML));
    match response {
        Ok(response) => response,
        Err(_) => error_response(missing()),
    }
}

async fn checkout_return(
    State(state): State<Arc<ReturnState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    if !valid_slug(&slug) {
        return error_response(missing());
    }
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty());
    match host {
        Some(host) if state.targets.contains(&(host.to_owned(), slug)) => page(),
        _ => error_response(missing()),
    }
}

/// Build the checkout-return router over exact registered Holding targets.
/// Composition supplies one target per registered Holding host.
pub fn checkout_return_router(targets: Vec<CheckoutReturnTarget>) -> Result<Router, BusinessError> {
    router_with_targets(targets)
}

/// Target-injection path used by `checkout_return_router` and crate tests.
pub fn router_with_targets(targets: Vec<CheckoutReturnTarget>) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(CHECKOUT_RETURN_PATH, get(checkout_return))
        .with_state(Arc::new(configure(targets)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> CheckoutReturnTarget {
        CheckoutReturnTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
        }
    }

    #[test]
    fn pins_exact_retained_html_and_csp() {
        assert_eq!(
            CHECKOUT_RETURN_HTML,
            "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Payment update</title><body><main><h1>Payment update</h1><p>You can return to your cashier. They will confirm the payment with Stripe and give you a receipt.</p><p>If you cancelled checkout, tell your cashier before trying another payment.</p></main></body></html>"
        );
        assert_eq!(
            RETURN_CSP,
            "default-src 'none'; frame-ancestors 'none'; base-uri 'none'"
        );
        assert_eq!(
            CHECKOUT_RETURN_PATH,
            "/api/v1/holdings/{holding_slug}/pos/checkout/return"
        );
    }

    #[test]
    fn configuration_requires_exact_distinct_targets() {
        assert!(configure(vec![target()]).is_ok());
        assert!(configure(vec![target(), target()]).is_err());
        assert!(configure(vec![]).is_err());
        assert!(configure(vec![CheckoutReturnTarget {
            host: String::new(),
            holding_slug: "acme".to_owned(),
        }])
        .is_err());
        assert!(configure(vec![CheckoutReturnTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "Acme".to_owned(),
        }])
        .is_err());
    }

    #[test]
    fn valid_slug_is_bounded_lowercase() {
        assert!(valid_slug("acme-1_a"));
        assert!(!valid_slug(""));
        assert!(!valid_slug("Acme"));
        assert!(!valid_slug("../acme"));
        assert!(!valid_slug(&"a".repeat(129)));
    }
}
