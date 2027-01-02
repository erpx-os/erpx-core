//! Native Customer 360 customer directory HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, one exact directory
//! path and one bounded keyset query. Normal Account session resolution,
//! selected Company/branch/department scope and the serializable owner unit
//! remain composition responsibilities behind [`CustomerDirectoryHttpBackend`].
use crate::domain::directory::{CustomerDirectoryPage, CustomerDirectoryQuery, request_invalid};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const QUERY_LIMIT: usize = 4 * 1024;

pub type CustomerDirectoryHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CustomerDirectoryHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: CustomerDirectoryQuery,
}

pub trait CustomerDirectoryHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: CustomerDirectoryHttpReadRequest<'a>,
    ) -> CustomerDirectoryHttpFuture<'a, CustomerDirectoryPage>;
}

pub struct CustomerDirectoryHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub company_id: String,
    pub backend: Arc<dyn CustomerDirectoryHttpBackend>,
}

struct CustomerDirectoryHttpState {
    targets: BTreeMap<(String, String, String), CustomerDirectoryHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_DIRECTORY_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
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
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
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
fn target<'a>(
    state: &'a CustomerDirectoryHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CustomerDirectoryHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let requested = unique_header(headers, HeaderName::from_static("x-erpx-context-company"))?;
    if let Some(target) = requested.and_then(|company| {
        state
            .targets
            .get(&(host.to_owned(), slug.to_owned(), company.to_owned()))
    }) {
        return Ok(target);
    }
    let mut candidates = state
        .targets
        .iter()
        .filter(|((h, s, _), _)| h == host && s == slug);
    let (_, target) = candidates.next().ok_or_else(missing)?;
    if requested.is_some() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your work role changed. Reload and review before submitting.",
        ));
    }
    if candidates.next().is_some() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_COMPANY_REQUIRED",
            "Select the Company before reading this Holding workspace.",
        ));
    }
    Ok(target)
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
                return Err(request_invalid());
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
    String::from_utf8(out).map_err(|_| request_invalid())
}

fn query(request: &Request) -> Result<CustomerDirectoryQuery, BusinessError> {
    let Some(raw) = request.uri().query() else {
        return Ok(CustomerDirectoryQuery::default());
    };
    if raw.chars().count() > QUERY_LIMIT {
        return Err(request_invalid());
    }
    let mut parsed = CustomerDirectoryQuery::default();
    let mut seen = std::collections::BTreeSet::new();
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        if !seen.insert(name.clone()) {
            return Err(request_invalid());
        }
        match name.as_str() {
            "cursor" => parsed.cursor = Some(value),
            "limit" => {
                parsed.limit = Some(value.parse::<u16>().map_err(|_| request_invalid())?);
            }
            _ => return Err(request_invalid()),
        }
    }
    parsed.validate()?;
    Ok(parsed)
}

pub fn customer_directory_http_router(
    targets: Vec<CustomerDirectoryHttpTarget>,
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
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/customers",
            get(read_directory),
        )
        .with_state(Arc::new(CustomerDirectoryHttpState {
            targets: configured,
        })))
}

async fn read_directory(
    State(state): State<Arc<CustomerDirectoryHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let query = query(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| request_invalid())?;
        target
            .backend
            .read(CustomerDirectoryHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                query,
            })
            .await
    }
    .await;
    match result {
        Ok(page) => bounded(serde_json::json!({"data": page})),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Probe;

    impl CustomerDirectoryHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            _request: CustomerDirectoryHttpReadRequest<'a>,
        ) -> CustomerDirectoryHttpFuture<'a, CustomerDirectoryPage> {
            Box::pin(async move {
                Ok(CustomerDirectoryPage {
                    items: Vec::new(),
                    has_more: false,
                    next_cursor: None,
                })
            })
        }
    }

    fn dir_target(company_id: &str) -> CustomerDirectoryHttpTarget {
        CustomerDirectoryHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: company_id.into(),
            backend: Arc::new(Probe),
        }
    }

    fn state(targets: Vec<CustomerDirectoryHttpTarget>) -> CustomerDirectoryHttpState {
        CustomerDirectoryHttpState {
            targets: targets
                .into_iter()
                .map(|target| {
                    (
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.company_id.clone(),
                        ),
                        target,
                    )
                })
                .collect(),
        }
    }

    fn err(result: Result<&CustomerDirectoryHttpTarget, BusinessError>) -> BusinessError {
        match result {
            Err(error) => error,
            Ok(_) => panic!("expected target selection error"),
        }
    }

    fn headers(company: Option<&str>) -> HeaderMap {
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

    #[test]
    fn configuration_keys_by_exact_host_holding_company_triple() {
        assert!(customer_directory_http_router(vec![dir_target("company-1")]).is_ok());
        assert!(
            customer_directory_http_router(vec![dir_target("company-1"), dir_target("company-2")])
                .is_ok()
        );
        assert!(
            customer_directory_http_router(vec![dir_target("company-1"), dir_target("company-1")])
                .is_err()
        );
        assert!(customer_directory_http_router(vec![dir_target("")]).is_err());
    }

    #[test]
    fn selection_picks_exact_company_and_preserves_single_target_without_header() {
        let multi = state(vec![dir_target("company-1"), dir_target("company-2")]);
        assert_eq!(
            target(&multi, &headers(Some("company-2")), "acme")
                .unwrap()
                .company_id,
            "company-2"
        );
        let single = state(vec![dir_target("company-1")]);
        assert_eq!(
            target(&single, &headers(None), "acme").unwrap().company_id,
            "company-1"
        );
    }

    #[test]
    fn selection_fails_closed_on_ambiguous_missing_or_explicit_mismatch() {
        let multi = state(vec![dir_target("company-1"), dir_target("company-2")]);
        let missing = err(target(&multi, &headers(None), "acme"));
        assert_eq!(missing.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(missing.kind, FailureKind::Conflict);
        let forged = err(target(&multi, &headers(Some("company-unknown")), "acme"));
        assert_eq!(forged.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged.kind, FailureKind::Conflict);
        let single = state(vec![dir_target("company-1")]);
        let mismatched = err(target(&single, &headers(Some("company-unknown")), "acme"));
        assert_eq!(mismatched.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(mismatched.kind, FailureKind::Conflict);
        let mut duplicate = headers(Some("company-1"));
        duplicate.append(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-2"),
        );
        assert_eq!(
            err(target(&multi, &duplicate, "acme")).kind,
            FailureKind::InvalidInput
        );
        let mut invalid = HeaderMap::new();
        invalid.insert(header::HOST, HeaderValue::from_static("acme.example.test"));
        invalid.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_bytes(&[0xff]).unwrap(),
        );
        assert_eq!(
            err(target(&multi, &invalid, "acme")).kind,
            FailureKind::InvalidInput
        );
    }

    #[test]
    fn selection_404s_unknown_host_or_slug() {
        let known = state(vec![dir_target("company-1")]);
        let mut wrong_host = headers(Some("company-1"));
        wrong_host.insert(
            header::HOST,
            HeaderValue::from_static("unknown.example.test"),
        );
        assert_eq!(err(target(&known, &wrong_host, "acme")).code, "NOT_FOUND");
        assert_eq!(
            err(target(&known, &headers(Some("company-1")), "unknown")).code,
            "NOT_FOUND"
        );
    }
}
