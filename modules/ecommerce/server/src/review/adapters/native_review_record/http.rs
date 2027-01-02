//! Native Ecommerce review-record owner-local axum ingress.
//!
//! Transport facts only: exact Host/Holding targets with one dedicated
//! pool each, an authorized Company scope header and the closed
//! Channel/Listing kind plus record identity in the path. The owner
//! reader executes the one closed r3 statement for the kind; no SQL,
//! relation name or kind outside the closed pair is accepted from the
//! wire and every failure maps to a named error.

use crate::review::adapters::native_review_record::application::{ReviewRecordRead, read_review_record};
use crate::review::adapters::native_review_record::domain::{ReviewKind, ReviewRecordScope, valid_id};
use crate::review::adapters::native_review_record::postgres::PgReviewRecordRead;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReviewRecordTarget {
    pub host: String,
    pub holding_slug: String,
}

struct AppState {
    targets: BTreeMap<(String, String), Arc<dyn ReviewRecordRead>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "ECOMMERCE_REVIEW_RECORD_REQUEST_INVALID",
        "Use one bounded Ecommerce review record scope.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ECOMMERCE_REVIEW_RECORD_CONFIG_INVALID",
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

/// The authorized scope from the Company header plus the path kind/record.
fn scope_from_headers(
    headers: &HeaderMap,
    kind: &str,
    record_id: &str,
) -> Result<ReviewRecordScope, BusinessError> {
    let kind = ReviewKind::parse(kind).ok_or_else(invalid)?;
    if !valid_id(record_id) {
        return Err(invalid());
    }
    let company = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|value| valid_id(value))
        .ok_or_else(invalid)?
        .to_owned();
    Ok(ReviewRecordScope {
        kind,
        record_id: record_id.to_owned(),
        company_id: company,
    })
}

/// Build the router with one shared pool.
pub fn router(
    pool: DatabasePool,
    targets: Vec<ReviewRecordTarget>,
) -> Result<Router, BusinessError> {
    router_for_holdings(
        targets
            .into_iter()
            .map(|target| (target, pool.clone()))
            .collect(),
    )
}

/// Build the router with one dedicated reader/pool per Holding, keyed by
/// `(host, holding_slug)`. Duplicate or malformed targets fail closed.
pub fn router_for_holdings(
    targets: Vec<(ReviewRecordTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, pool) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    Arc::new(PgReviewRecordRead::new(pool)) as Arc<dyn ReviewRecordRead>,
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
            "/api/v1/holdings/{holding_slug}/ecommerce/review-records/{kind}/{record_id}",
            get(read),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}

async fn read(
    State(state): State<Arc<AppState>>,
    Path((slug, kind, record_id)): Path<(String, String, String)>,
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
        let reader = state
            .targets
            .get(&(host, slug))
            .ok_or_else(missing)?
            .clone();
        let scope = scope_from_headers(&headers, &kind, &record_id)?;
        read_review_record(reader.as_ref(), &scope).await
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
    fn scope_headers_require_one_valid_company_and_closed_kind() {
        for (kind, record) in [("channel", "channel-1"), ("listing", "listing-1")] {
            let scope = scope_from_headers(
                &headers(&[("x-erpx-context-company", "company-1")]),
                kind,
                record,
            )
            .unwrap();
            assert_eq!(scope.kind.as_str(), kind);
            assert_eq!(scope.record_id, record);
            assert_eq!(scope.company_id, "company-1");
        }

        for bad_headers in [
            headers(&[]),
            headers(&[("x-erpx-context-company", "bad id")]),
            headers(&[("x-erpx-context-company", "")]),
        ] {
            assert_eq!(
                scope_from_headers(&bad_headers, "channel", "channel-1")
                    .unwrap_err()
                    .code,
                "ECOMMERCE_REVIEW_RECORD_REQUEST_INVALID"
            );
        }
        for bad_kind in ["", "checkout", "cart", "Channel", "listings"] {
            assert_eq!(
                scope_from_headers(
                    &headers(&[("x-erpx-context-company", "company-1")]),
                    bad_kind,
                    "channel-1",
                )
                .unwrap_err()
                .code,
                "ECOMMERCE_REVIEW_RECORD_REQUEST_INVALID",
                "{bad_kind}"
            );
        }
        assert_eq!(
            scope_from_headers(
                &headers(&[("x-erpx-context-company", "company-1")]),
                "listing",
                "bad id",
            )
            .unwrap_err()
            .code,
            "ECOMMERCE_REVIEW_RECORD_REQUEST_INVALID"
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
            scope_from_headers(&map, "channel", "channel-1")
                .unwrap_err()
                .code,
            "ECOMMERCE_REVIEW_RECORD_REQUEST_INVALID"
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
            "ECOMMERCE_REVIEW_RECORD_CONFIG_INVALID"
        );
    }
}
