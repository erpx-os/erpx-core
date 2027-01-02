//! Native exact-path `GET /ecommerce` dispatch ingress.
//!
//! The retained TypeScript route dispatches one GET on the query: a bare
//! request reads the workspace (channels, listings, carts, checkouts plus
//! product/party/warehouse candidates and purchase controls) and `id=<…>`
//! reads one checkout detail merged from the native `{checkout}` reply and
//! the owner order/link parts. This router owns that exact-path dispatch:
//! the checkout core reuses `CheckoutDetailBackend`, workspace and parts
//! call the `EcommerceRouteHttpBackend` port. Session, scope, purchase
//! admission and cross-owner candidate reads stay composition duties; the
//! router never mints an actor or falls back to TypeScript.
use crate::cart::adapters::ecommerce_cart_http::{cart_wire_record_id, valid_cart_detail, valid_cart_detail_context};
use crate::shared::domain::command::request_invalid;
use erpx_platform_runtime_server::public::http_support::{
    body::to_bytes, header, routing::get, serde_json, HeaderMap, HeaderName, HeaderValue,
    IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const QUERY_LIMIT: usize = 4 * 1024;

pub type EcommerceRouteHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Composition-owned workspace and checkout-parts reads. `workspace`
/// returns the exact `{data, context}` reply value; `checkout_parts`
/// returns the owner parts object (`order`, `fulfillmentLinks`,
/// `returnLinks`, optional `purchase`) merged under the native checkout.
pub trait EcommerceRouteHttpBackend: Send + Sync {
    fn workspace<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> EcommerceRouteHttpFuture<'a, serde_json::Value>;

    fn detail<'a>(
        &'a self,
        headers: &'a HeaderMap,
        detail: EcommerceDetail,
    ) -> EcommerceRouteHttpFuture<'a, serde_json::Value>;

    fn authenticate<'a>(&'a self, headers: &'a HeaderMap) -> EcommerceRouteHttpFuture<'a, ()> {
        Box::pin(async move { self.workspace(headers).await.map(|_| ()) })
    }
}

/// One bounded dispatch of the retained `GET /ecommerce` query.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EcommerceRouteQuery {
    Workspace,
    Detail(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EcommerceDetail {
    Cart(String),
    Checkout(String),
    CheckoutWithOrder(String),
}

pub struct EcommerceRouteHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub company_id: String,
    pub route_backend: Arc<dyn EcommerceRouteHttpBackend>,
}

struct EcommerceRouteHttpState {
    targets: BTreeMap<(String, String, String), EcommerceRouteHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "ECOMMERCE_ROUTE_REQUEST_INVALID",
        "Use one bounded Ecommerce request.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ECOMMERCE_ROUTE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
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

struct ParsedTarget<'a> {
    target: &'a EcommerceRouteHttpTarget,
    selection: Result<(), BusinessError>,
}

impl ParsedTarget<'_> {
    async fn require_selection(&self, headers: &HeaderMap) -> Result<(), BusinessError> {
        let Err(selection) = &self.selection else {
            return Ok(());
        };
        let selection = selection.clone();
        self.target.route_backend.authenticate(headers).await?;
        Err(selection)
    }
}

fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

fn company_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_COMPANY_REQUIRED",
        "Select the Company before reading this Holding workspace.",
    )
}

fn target<'a>(
    state: &'a EcommerceRouteHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<ParsedTarget<'a>, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let requested = unique_header(headers, HeaderName::from_static("x-erpx-context-company"))?;
    let mut candidates = state
        .targets
        .iter()
        .filter(|((h, s, _), _)| h == host && s == slug);
    let Some((_, first)) = candidates.next() else {
        return Err(missing());
    };
    let (target, selection) = match requested {
        Some(company) => {
            match state
                .targets
                .get(&(host.to_owned(), slug.to_owned(), company.to_owned()))
            {
                Some(target) => (target, Ok(())),
                None => (first, Err(context_changed())),
            }
        }
        None => {
            if candidates.next().is_some() {
                (first, Err(company_required()))
            } else {
                (first, Ok(()))
            }
        }
    };
    let origin = unique_header(headers, HeaderName::from_static("origin"))?;
    if origin.is_some_and(|value| value != target.origin)
        || unique_header(headers, HeaderName::from_static("sec-fetch-site"))?
            .is_some_and(|site| site != "same-origin")
    {
        return Err(origin_forbidden());
    }
    Ok(ParsedTarget { target, selection })
}

fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex);
            let low = bytes.get(index + 2).copied().and_then(hex);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(malformed());
            };
            out.push(high * 16 + low);
            index += 3;
        } else if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| malformed())
}

/// Exact retained-route dispatch. No parameter (or an empty `id`, which the
/// retained route treats as absent) reads the workspace; one bounded
/// non-empty `id` reads that checkout detail. Anything else is malformed,
/// never ignored.
fn within_query_bound(raw: &str) -> bool {
    raw.chars().count() <= QUERY_LIMIT
}

pub fn ecommerce_route_query(request: &Request) -> Result<EcommerceRouteQuery, BusinessError> {
    let raw = request.uri().query().unwrap_or("");
    if !within_query_bound(raw) {
        return Err(malformed());
    }
    let mut checkout_id: Option<String> = None;
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        match name.as_str() {
            "id" if checkout_id.is_none() => {
                if valid_id(&value) {
                    checkout_id = Some(value);
                } else if !value.is_empty() {
                    return Err(malformed());
                }
            }
            _ => return Err(malformed()),
        }
    }
    Ok(match checkout_id {
        Some(id) => EcommerceRouteQuery::Detail(id),
        None => EcommerceRouteQuery::Workspace,
    })
}

/// Register one exact `host` + `holding_slug` target per registered Holding.
pub fn ecommerce_route_http_router(
    targets: Vec<EcommerceRouteHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || target.company_id.is_empty()
            || configured
                .insert(
                    (
                        target.host.clone(),
                        target.holding_slug.clone(),
                        target.company_id.clone(),
                    ),
                    target,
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
            "/api/v1/holdings/{holding_slug}/ecommerce",
            get(read_ecommerce_route),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/ecommerce/carts/{cart_id}",
            get(read_cart),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/ecommerce/checkouts/{checkout_id}",
            get(read_checkout),
        )
        .with_state(Arc::new(EcommerceRouteHttpState {
            targets: configured,
        })))
}

async fn read_cart(
    State(state): State<Arc<EcommerceRouteHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    read_detail(&state, &slug, request, EcommerceDetail::Cart(id)).await
}

async fn read_checkout(
    State(state): State<Arc<EcommerceRouteHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    read_detail(&state, &slug, request, EcommerceDetail::Checkout(id)).await
}

async fn read_detail(
    state: &EcommerceRouteHttpState,
    slug: &str,
    request: Request,
    detail: EcommerceDetail,
) -> Response {
    let result = async move {
        if request.uri().query().is_some_and(|query| !query.is_empty()) {
            return Err(request_invalid());
        }
        let (parts, body) = request.into_parts();
        let headers = parts.headers;
        let parsed = target(state, &headers, slug)?;
        if let EcommerceDetail::Cart(id) = &detail {
            if !headers.contains_key(header::ORIGIN)
                && unique_header(&headers, HeaderName::from_static("sec-fetch-site"))? != Some("same-origin")
            {
                return Err(origin_forbidden());
            }
            cart_wire_record_id(id)?;
        }
        let _ = to_bytes(body, 0).await.map_err(|_| malformed())?;
        parsed.require_selection(&headers).await?;
        let response = parsed.target.route_backend.detail(&headers, detail.clone()).await?;
        if let EcommerceDetail::Cart(id) = &detail {
            if !valid_cart_detail(&response["data"], id)
                || !valid_cart_detail_context(&response["context"])
            {
                return Err(crate::cart::adapters::ecommerce_cart_http::receipt_invalid());
            }
        }
        Ok(response)
    }.await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn read_ecommerce_route(
    State(state): State<Arc<EcommerceRouteHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let parsed = target(&state, request.headers(), &slug)?;
        let query = ecommerce_route_query(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        parsed.require_selection(&headers).await?;
        let found = parsed.target;
        match query {
            EcommerceRouteQuery::Detail(checkout_id) => {
                found.route_backend.detail(&headers, EcommerceDetail::CheckoutWithOrder(checkout_id)).await
            }
            EcommerceRouteQuery::Workspace => found.route_backend.workspace(&headers).await,
        }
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
    use erpx_platform_runtime_server::public::http_support::{serve, Body, Request as HttpRequest};
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<String>>,
        reject_auth: Mutex<bool>,
    }

    impl EcommerceRouteHttpBackend for Probe {
        fn authenticate<'a>(&'a self, _headers: &'a HeaderMap) -> EcommerceRouteHttpFuture<'a, ()> {
            self.seen.lock().unwrap().push("authenticate".into());
            let rejected = *self.reject_auth.lock().unwrap();
            Box::pin(async move {
                if rejected {
                    Err(BusinessError::new(
                        FailureKind::Unauthenticated,
                        "UNAUTHENTICATED",
                        "Sign in.",
                    ))
                } else {
                    Ok(())
                }
            })
        }

        fn workspace<'a>(
            &'a self,
            _headers: &'a HeaderMap,
        ) -> EcommerceRouteHttpFuture<'a, serde_json::Value> {
            self.seen.lock().unwrap().push("workspace".into());
            Box::pin(async { Ok(json!({"data":{"channels":[],"carts":[]},"context":{}})) })
        }

        fn detail<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            detail: EcommerceDetail,
        ) -> EcommerceRouteHttpFuture<'a, serde_json::Value> {
            if *self.reject_auth.lock().unwrap() {
                return Box::pin(async {
                    Err(BusinessError::new(FailureKind::Unauthenticated, "UNAUTHENTICATED", "Sign in."))
                });
            }
            self.seen.lock().unwrap().push(format!("{detail:?}"));
            Box::pin(async move {
                Ok(json!({
                    "data": {
                        "checkout":{"id":"checkout-1","status":"submitted"},
                        "order":{"id":"order-1"},
                        "fulfillmentLinks":[],
                        "returnLinks":[]
                    },
                    "context":{"companyId":"company-1"}
                }))
            })
        }
    }

    fn target_for(probe: Arc<Probe>, company_id: &str) -> EcommerceRouteHttpTarget {
        EcommerceRouteHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: company_id.into(),
            route_backend: probe,
        }
    }

    fn target(probe: Arc<Probe>) -> EcommerceRouteHttpTarget {
        target_for(probe, "company-1")
    }

    fn route_state(companies: &[&str]) -> EcommerceRouteHttpState {
        let probe = Arc::new(Probe::default());
        EcommerceRouteHttpState {
            targets: companies
                .iter()
                .map(|company| {
                    let built = target_for(probe.clone(), company);
                    (
                        (
                            built.host.clone(),
                            built.holding_slug.clone(),
                            built.company_id.clone(),
                        ),
                        built,
                    )
                })
                .collect(),
        }
    }

    fn route_headers(company: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("acme.example.test"));
        if let Some(company) = company {
            headers.insert(
                HeaderName::from_static("x-erpx-context-company"),
                HeaderValue::from_str(company).unwrap(),
            );
        }
        headers
    }

    fn gate_state(companies: &[&str], reject_auth: bool) -> (EcommerceRouteHttpState, Arc<Probe>) {
        let probe = Arc::new(Probe {
            reject_auth: Mutex::new(reject_auth),
            ..Probe::default()
        });
        let state = EcommerceRouteHttpState {
            targets: companies
                .iter()
                .map(|company| {
                    let built = target_for(probe.clone(), company);
                    (
                        (
                            built.host.clone(),
                            built.holding_slug.clone(),
                            built.company_id.clone(),
                        ),
                        built,
                    )
                })
                .collect(),
        };
        (state, probe)
    }

    fn route_err(result: Result<ParsedTarget<'_>, BusinessError>) -> BusinessError {
        match result {
            Err(error) => error,
            Ok(_) => panic!("expected target selection error"),
        }
    }

    fn request(uri: &str) -> HttpRequest {
        HttpRequest::builder()
            .uri(uri)
            .header("host", "acme.example.test")
            .body(Body::empty())
            .expect("request")
    }

    #[tokio::test]
    async fn detail_routes_reject_forged_authority_and_cross_site_reads() {
        let (state, probe) = gate_state(&["company-1"], true);
        for detail in [
            EcommerceDetail::Cart("cart-1".into()),
            EcommerceDetail::Checkout("checkout-1".into()),
        ] {
            for (site, expected) in [
                ("same-origin", StatusCode::UNAUTHORIZED),
                ("cross-site", StatusCode::FORBIDDEN),
            ] {
                let mut req = request("/api/v1/holdings/acme/ecommerce");
                for (key, value) in [
                    ("x-erpx-context-company", "company-1"),
                    ("x-erpx-context-user", "user-1"),
                    ("x-erpx-context-permissions", "commerce.read"),
                    ("x-erpx-context-modules", "ecommerce"),
                    ("x-erpx-context-expires-at", "9999999999999"),
                    ("x-erpx-context-branch", "forged"),
                    ("x-erpx-workspace-branch", "main"),
                    ("sec-fetch-site", site),
                ] {
                    req.headers_mut().insert(HeaderName::from_static(key), HeaderValue::from_static(value));
                }
                let response = read_detail(&state, "acme", req, detail.clone()).await;
                assert_eq!(response.status(), expected);
            }
        }
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn query_bound_counts_unicode_scalars() {
        assert!(within_query_bound(&"é".repeat(QUERY_LIMIT)));
        assert!(within_query_bound(&"😀".repeat(QUERY_LIMIT)));
        assert!(!within_query_bound(&"é".repeat(QUERY_LIMIT + 1)));
        assert!(!within_query_bound(&"😀".repeat(QUERY_LIMIT + 1)));
        assert!(within_query_bound("id=checkout-1"));
    }

    #[test]
    fn identifier_bound_counts_unicode_scalars() {
        assert!(valid_id(&"é".repeat(200)));
        assert!(!valid_id(&"é".repeat(201)));
        assert!(valid_id(&"😀".repeat(200)));
        assert!(!valid_id(&"😀".repeat(201)));
        assert!(!valid_id(""));
    }

    #[test]
    fn router_requires_exact_distinct_targets() {
        let probe = Arc::new(Probe::default());
        assert!(ecommerce_route_http_router(vec![target(probe.clone())]).is_ok());
        assert!(ecommerce_route_http_router(vec![]).is_err());
        assert!(
            ecommerce_route_http_router(vec![target(probe.clone()), target(probe.clone())])
                .is_err()
        );
        assert!(ecommerce_route_http_router(vec![
            target_for(probe.clone(), "company-1"),
            target_for(probe.clone(), "company-2")
        ])
        .is_ok());
        assert!(ecommerce_route_http_router(vec![target_for(probe, "")]).is_err());
    }

    #[test]
    fn selection_picks_exact_company_and_preserves_single_target() {
        let multi = route_state(&["company-1", "company-2"]);
        let exact = super::target(&multi, &route_headers(Some("company-2")), "acme").unwrap();
        assert_eq!(exact.target.company_id, "company-2");
        assert!(exact.selection.is_ok());
        let single = route_state(&["company-1"]);
        let only = super::target(&single, &route_headers(None), "acme").unwrap();
        assert_eq!(only.target.company_id, "company-1");
        assert!(only.selection.is_ok());
    }

    #[test]
    fn selection_defers_mismatch_or_ambiguity_to_fallback_target() {
        let multi = route_state(&["company-1", "company-2"]);
        let ambiguous = super::target(&multi, &route_headers(None), "acme").unwrap();
        assert_eq!(ambiguous.target.company_id, "company-1");
        let missing_company = ambiguous.selection.unwrap_err();
        assert_eq!(missing_company.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(missing_company.kind, FailureKind::Conflict);
        let forged =
            super::target(&multi, &route_headers(Some("company-unknown")), "acme").unwrap();
        assert_eq!(forged.target.company_id, "company-1");
        let forged = forged.selection.unwrap_err();
        assert_eq!(forged.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged.kind, FailureKind::Conflict);
        let single = route_state(&["company-1"]);
        let mismatched =
            super::target(&single, &route_headers(Some("company-unknown")), "acme").unwrap();
        assert_eq!(mismatched.target.company_id, "company-1");
        let mismatched = mismatched.selection.unwrap_err();
        assert_eq!(mismatched.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(mismatched.kind, FailureKind::Conflict);
        let mut duplicate = route_headers(Some("company-1"));
        duplicate.append(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-2"),
        );
        assert_eq!(
            route_err(super::target(&multi, &duplicate, "acme")).kind,
            FailureKind::InvalidInput
        );
    }

    #[tokio::test]
    async fn unauthenticated_forged_or_ambiguous_selection_never_reveals_409() {
        let (state, calls) = gate_state(&["company-1", "company-2"], true);
        for company in [Some("company-unknown"), None] {
            let headers = route_headers(company);
            let parsed = super::target(&state, &headers, "acme").unwrap();
            let error = parsed.require_selection(&headers).await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Unauthenticated);
            assert_ne!(error.code, "WORK_CONTEXT_CHANGED");
            assert_ne!(error.code, "WORK_COMPANY_REQUIRED");
        }
        assert_eq!(
            calls.seen.lock().unwrap().as_slice(),
            ["authenticate", "authenticate"]
        );
    }

    #[tokio::test]
    async fn authenticated_forged_or_ambiguous_selection_defers_then_conflicts() {
        let (state, calls) = gate_state(&["company-1", "company-2"], false);
        let forged_headers = route_headers(Some("company-unknown"));
        let forged = super::target(&state, &forged_headers, "acme").unwrap();
        let forged = forged.require_selection(&forged_headers).await.unwrap_err();
        assert_eq!(forged.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged.kind, FailureKind::Conflict);
        let ambiguous_headers = route_headers(None);
        let ambiguous = super::target(&state, &ambiguous_headers, "acme").unwrap();
        let ambiguous = ambiguous
            .require_selection(&ambiguous_headers)
            .await
            .unwrap_err();
        assert_eq!(ambiguous.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(ambiguous.kind, FailureKind::Conflict);
        assert_eq!(
            calls.seen.lock().unwrap().as_slice(),
            ["authenticate", "authenticate"]
        );
        calls.seen.lock().unwrap().clear();
        let exact_headers = route_headers(Some("company-2"));
        let exact = super::target(&state, &exact_headers, "acme").unwrap();
        assert!(exact.require_selection(&exact_headers).await.is_ok());
        assert!(calls.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn selection_404s_unknown_host_or_slug_and_forbids_foreign_origin() {
        let known = route_state(&["company-1"]);
        let mut wrong_host = route_headers(Some("company-1"));
        wrong_host.insert(
            header::HOST,
            HeaderValue::from_static("unknown.example.test"),
        );
        assert_eq!(
            route_err(super::target(&known, &wrong_host, "acme")).code,
            "NOT_FOUND"
        );
        assert_eq!(
            route_err(super::target(
                &known,
                &route_headers(Some("company-1")),
                "unknown"
            ))
            .code,
            "NOT_FOUND"
        );
        assert_eq!(
            route_err(super::target(&known, &route_headers(None), "unknown")).code,
            "NOT_FOUND"
        );
        let mut foreign = route_headers(None);
        foreign.insert(
            HeaderName::from_static("origin"),
            HeaderValue::from_static("https://unknown.example.test"),
        );
        let forbidden = route_err(super::target(&known, &foreign, "acme"));
        assert_eq!(forbidden.code, "ORIGIN_FORBIDDEN");
        assert_eq!(forbidden.kind, FailureKind::Forbidden);
    }

    #[test]
    fn query_dispatch_matches_the_retained_route() {
        assert_eq!(
            ecommerce_route_query(&request("/api/v1/holdings/acme/ecommerce")).unwrap(),
            EcommerceRouteQuery::Workspace
        );
        assert_eq!(
            ecommerce_route_query(&request("/api/v1/holdings/acme/ecommerce?id=")).unwrap(),
            EcommerceRouteQuery::Workspace
        );
        assert_eq!(
            ecommerce_route_query(&request("/api/v1/holdings/acme/ecommerce?id=checkout%2D1"))
                .unwrap(),
            EcommerceRouteQuery::Detail("checkout-1".into())
        );
        for uri in [
            "/api/v1/holdings/acme/ecommerce?view=x",
            "/api/v1/holdings/acme/ecommerce?id=a&id=b",
            "/api/v1/holdings/acme/ecommerce?id=%zz",
        ] {
            assert_eq!(
                ecommerce_route_query(&request(uri)).unwrap_err().code,
                "ECOMMERCE_ROUTE_REQUEST_INVALID",
                "{uri}"
            );
        }
    }

    async fn roundtrip(addr: std::net::SocketAddr, path: &str) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let raw =
            format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n");
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .expect("status line");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body)
    }

    #[tokio::test]
    async fn exact_path_dispatches_workspace_and_merged_checkout() {
        let probe = Arc::new(Probe::default());
        let router = ecommerce_route_http_router(vec![target(probe.clone())]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let (status, body) = roundtrip(addr, "/api/v1/holdings/acme/ecommerce").await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("\"channels\""), "{body}");

        let (status, body) = roundtrip(addr, "/api/v1/holdings/acme/ecommerce?id=checkout-1").await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("\"checkout\""), "{body}");
        assert!(body.contains("\"order\""), "{body}");
        assert!(body.contains("\"fulfillmentLinks\""), "{body}");
        assert!(body.contains("\"context\""), "{body}");

        let (status, body) = roundtrip(addr, "/api/v1/holdings/acme/ecommerce?kind=cart").await;
        assert_eq!(status, 422, "{body}");
        assert!(body.contains("ECOMMERCE_ROUTE_REQUEST_INVALID"), "{body}");

        server.abort();
        assert_eq!(
            probe.seen.lock().unwrap().clone(),
            vec![
                "workspace".to_owned(),
                r#"CheckoutWithOrder("checkout-1")"#.to_owned(),
            ]
        );
    }
}
