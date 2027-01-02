//! Native Ecommerce checkout-detail owner-local axum ingress.
//!
//! Transport facts only: exact Host/Holding targets with one dedicated
//! pool each, an authorized Company scope header and optional
//! Branch/Department selectors (the lane-39 workspace headers). The
//! owner reader executes the one closed r3 statement; no SQL or
//! relation name is accepted from the wire and every failure maps to a
//! named error.

use crate::checkout::adapters::native_checkout_detail::backend::{
    CheckoutDetailBackend, HeaderCheckoutDetailSession, LocalCheckoutDetailBackend,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckoutDetailTarget {
    pub host: String,
    pub holding_slug: String,
}

/// One registered Holding target bound to its owner-local backend.
/// Composition mounts only this target plus [`router_for_backends`].
pub struct CheckoutDetailBackendTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn CheckoutDetailBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), Arc<dyn CheckoutDetailBackend>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub(crate) fn invalid() -> BusinessError {
    BusinessError::invalid(
        "ECOMMERCE_CHECKOUT_DETAIL_REQUEST_INVALID",
        "Use one bounded Ecommerce checkout scope.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ECOMMERCE_CHECKOUT_DETAIL_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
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

fn bounded(body: serde_json::Value) -> Response {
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

/// Build the router with one shared pool, the header session port and
/// the Postgres detail read per registered Holding target.
pub fn router(
    pool: DatabasePool,
    targets: Vec<CheckoutDetailTarget>,
) -> Result<Router, BusinessError> {
    router_for_holdings(
        targets
            .into_iter()
            .map(|target| (target, pool.clone()))
            .collect(),
    )
}

/// Build the router with one dedicated pool per Holding, keyed by
/// `(host, holding_slug)`. Duplicate or malformed targets fail closed.
pub fn router_for_holdings(
    targets: Vec<(CheckoutDetailTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    router_for_backends(
        targets
            .into_iter()
            .map(|(target, pool)| CheckoutDetailBackendTarget {
                host: target.host,
                holding_slug: target.holding_slug,
                backend: Arc::new(LocalCheckoutDetailBackend::pg(
                    pool,
                    Arc::new(HeaderCheckoutDetailSession),
                )),
            })
            .collect(),
    )
}

/// Build the router from owner-local backends, keyed by
/// `(host, holding_slug)`. Duplicate or malformed targets fail closed.
pub fn router_for_backends(
    targets: Vec<CheckoutDetailBackendTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    target.backend,
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/ecommerce/checkouts/{checkout_id}",
            get(read),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}

async fn read(
    State(state): State<Arc<AppState>>,
    Path((slug, checkout_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    // Own the transport facts before awaiting: a borrow of `Request<Body>`
    // across an await would make the handler future !Send.
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async move {
        if !valid_slug(&slug) || query.is_some_and(|value| !value.is_empty()) {
            return Err(invalid());
        }
        let host = unique_header(&headers, header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let backend = state
            .targets
            .get(&(host, slug))
            .ok_or_else(missing)?
            .clone();
        backend.checkout_detail(&headers, &checkout_id).await
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkout::adapters::native_checkout_detail::backend::scope_from_headers;
    use erpx_platform_runtime_server::public::http_support::HeaderValue as HeaderVal;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                HeaderName::from_static(name),
                HeaderVal::from_str(value).unwrap(),
            );
        }
        map
    }

    #[test]
    fn scope_headers_require_one_valid_company() {
        let scope = scope_from_headers(
            &headers(&[
                ("x-erpx-context-company", "company-1"),
                ("x-erpx-workspace-branch", "branch-1"),
            ]),
            "checkout-1",
        )
        .unwrap();
        assert_eq!(scope.checkout_id, "checkout-1");
        assert_eq!(scope.company_id, "company-1");
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scope.department_id, None);

        for bad in [
            headers(&[]),
            headers(&[("x-erpx-context-company", "bad id")]),
            headers(&[
                ("x-erpx-context-company", "company-1"),
                ("x-erpx-workspace-branch", "bad id"),
            ]),
            headers(&[
                ("x-erpx-context-company", "company-1"),
                ("x-erpx-workspace-department", ""),
            ]),
        ] {
            assert_eq!(
                scope_from_headers(&bad, "checkout-1").unwrap_err().code,
                "ECOMMERCE_CHECKOUT_DETAIL_REQUEST_INVALID"
            );
        }
        assert_eq!(
            scope_from_headers(
                &headers(&[("x-erpx-context-company", "company-1")]),
                "bad id"
            )
            .unwrap_err()
            .code,
            "ECOMMERCE_CHECKOUT_DETAIL_REQUEST_INVALID"
        );
    }

    #[test]
    fn duplicate_scope_header_fails_closed() {
        let mut map = headers(&[("x-erpx-context-company", "company-1")]);
        map.append(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderVal::from_static("company-2"),
        );
        assert_eq!(
            scope_from_headers(&map, "checkout-1").unwrap_err().code,
            "ECOMMERCE_CHECKOUT_DETAIL_REQUEST_INVALID"
        );
    }

    #[test]
    fn router_for_backends_requires_distinct_exact_targets() {
        fn target(host: &str, holding_slug: &str) -> CheckoutDetailBackendTarget {
            CheckoutDetailBackendTarget {
                host: host.to_owned(),
                holding_slug: holding_slug.to_owned(),
                backend: Arc::new(LocalCheckoutDetailBackend::fail_closed()),
            }
        }
        for targets in [
            Vec::new(),
            vec![
                target("acme.example.test", "acme"),
                target("acme.example.test", "acme"),
            ],
            vec![target("acme.example.test", "Acme")],
            vec![target("", "acme")],
        ] {
            assert_eq!(
                router_for_backends(targets).err().unwrap().code,
                "ECOMMERCE_CHECKOUT_DETAIL_CONFIG_INVALID"
            );
        }
        assert!(router_for_backends(vec![target("acme.example.test", "acme")]).is_ok());
        assert!(
            router_for_backends(vec![
                target("acme.example.test", "acme"),
                target("northstar.example.test", "northstar"),
            ])
            .is_ok()
        );
    }

    #[test]
    fn validation_helpers_reject_bad_targets() {
        assert!(valid_slug("acme"));
        assert!(!valid_slug("Acme"));
        assert_eq!(
            status(FailureKind::InvalidInput),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(status(FailureKind::NotFound), StatusCode::NOT_FOUND);
        assert_eq!(
            status(FailureKind::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            configuration_invalid().code,
            "ECOMMERCE_CHECKOUT_DETAIL_CONFIG_INVALID"
        );
    }
}
