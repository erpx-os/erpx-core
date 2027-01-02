//! Native Executive customer-activity metric HTTP source.
//!
//! Transport facts only: a registered Host/Holding target, one bounded
//! `from`/`to`/`breakdown` query and the counted groups. Current Account
//! authority, selected Company/branch/department scope, Support history
//! purchase and the serializable owner unit remain composition responsibilities
//! behind [`CustomerActivityMetricHttpBackend`].
use crate::executive_timeline::domain::{
    CustomerActivityBreakdown, CustomerActivityMetricGroup, CustomerActivityMetricQuery,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const QUERY_LIMIT: usize = 1024;

pub type CustomerActivityMetricHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CustomerActivityMetricHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: CustomerActivityMetricQuery,
}

pub trait CustomerActivityMetricHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: CustomerActivityMetricHttpReadRequest<'a>,
    ) -> CustomerActivityMetricHttpFuture<'a, Vec<CustomerActivityMetricGroup>>;
}

pub struct CustomerActivityMetricHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub company_id: String,
    pub backend: Arc<dyn CustomerActivityMetricHttpBackend>,
}

struct CustomerActivityMetricHttpState {
    targets: BTreeMap<(String, String, String), CustomerActivityMetricHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_ACTIVITY_METRIC_REQUEST_INVALID",
        "Use one bounded customer activity metric request.",
    )
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_ACTIVITY_METRIC_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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
fn target<'a>(
    state: &'a CustomerActivityMetricHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CustomerActivityMetricHttpTarget, BusinessError> {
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
    if candidates.next().is_some() {
        return Err(if requested.is_some() {
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting.",
            )
        } else {
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            )
        });
    }
    if requested.is_some_and(|company| company != target.company_id) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your work role changed. Reload and review before submitting.",
        ));
    }
    Ok(target)
}
fn require_origin(
    target: &CustomerActivityMetricHttpTarget,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    let origin = unique_header(headers, header::ORIGIN)?;
    if origin.is_some_and(|value| value != target.origin) {
        return Err(origin_forbidden());
    }
    Ok(())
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
                return Err(invalid());
            };
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| invalid())
}
fn integer(value: &str) -> Result<i64, BusinessError> {
    let parsed = value.parse::<i64>().map_err(|_| invalid())?;
    if parsed.to_string() != value {
        return Err(invalid());
    }
    Ok(parsed)
}

fn parse(query: &str) -> Result<CustomerActivityMetricQuery, BusinessError> {
    if query.chars().count() > QUERY_LIMIT {
        return Err(invalid());
    }
    let mut from = None;
    let mut to = None;
    let mut breakdown = None;
    for pair in query.split('&').filter(|value| !value.is_empty()) {
        let (name, value) = pair.split_once('=').ok_or_else(invalid)?;
        let value = percent_decode(value)?;
        match name {
            "from" if from.is_none() => from = Some(integer(&value)?),
            "to" if to.is_none() => to = Some(integer(&value)?),
            "breakdown" if breakdown.is_none() => {
                breakdown = Some(match value.as_str() {
                    "month" => CustomerActivityBreakdown::Month,
                    "source_type" => CustomerActivityBreakdown::SourceType,
                    _ => return Err(invalid()),
                });
            }
            _ => return Err(invalid()),
        }
    }
    let query = CustomerActivityMetricQuery {
        from: from.ok_or_else(invalid)?,
        to: to.ok_or_else(invalid)?,
        breakdown: breakdown.ok_or_else(invalid)?,
    };
    query.validate()?;
    Ok(query)
}

async fn read(
    State(state): State<Arc<CustomerActivityMetricHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().unwrap_or("").to_owned();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        require_origin(target, &headers)?;
        let query = parse(&query)?;
        target
            .backend
            .read(CustomerActivityMetricHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                query,
            })
            .await
    }
    .await;
    match result {
        Ok(groups) => bounded(serde_json::json!({"data":{"groups": groups}})),
        Err(error) => error_response(error),
    }
}

pub fn customer_activity_metric_http_router(
    targets: Vec<CustomerActivityMetricHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/customers/activity-metric",
            get(read),
        )
        .with_state(Arc::new(CustomerActivityMetricHttpState {
            targets: configured,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Probe;

    impl CustomerActivityMetricHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            _request: CustomerActivityMetricHttpReadRequest<'a>,
        ) -> CustomerActivityMetricHttpFuture<'a, Vec<CustomerActivityMetricGroup>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    fn metric_target(company_id: &str) -> CustomerActivityMetricHttpTarget {
        CustomerActivityMetricHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: company_id.into(),
            backend: Arc::new(Probe),
        }
    }

    fn state(targets: Vec<CustomerActivityMetricHttpTarget>) -> CustomerActivityMetricHttpState {
        CustomerActivityMetricHttpState {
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

    fn err(result: Result<&CustomerActivityMetricHttpTarget, BusinessError>) -> BusinessError {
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
        assert!(customer_activity_metric_http_router(vec![metric_target("company-1")]).is_ok());
        assert!(
            customer_activity_metric_http_router(vec![
                metric_target("company-1"),
                metric_target("company-2"),
            ])
            .is_ok()
        );
        assert!(
            customer_activity_metric_http_router(vec![
                metric_target("company-1"),
                metric_target("company-1"),
            ])
            .is_err()
        );
        assert!(customer_activity_metric_http_router(vec![metric_target("")]).is_err());
    }

    #[test]
    fn selection_picks_exact_company_and_preserves_single_target() {
        let multi = state(vec![metric_target("company-1"), metric_target("company-2")]);
        let picked = target(&multi, &headers(Some("company-2")), "acme").unwrap();
        assert_eq!(picked.company_id, "company-2");
        let single = state(vec![metric_target("company-1")]);
        assert_eq!(
            target(&single, &headers(None), "acme").unwrap().company_id,
            "company-1"
        );
        assert_eq!(
            target(&single, &headers(Some("company-1")), "acme")
                .unwrap()
                .company_id,
            "company-1"
        );
        let sole_mismatch = err(target(&single, &headers(Some("company-unknown")), "acme"));
        assert_eq!(sole_mismatch.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(sole_mismatch.kind, FailureKind::Conflict);
    }

    #[test]
    fn selection_fails_closed_on_ambiguous_or_missing_multi_company() {
        let multi = state(vec![metric_target("company-1"), metric_target("company-2")]);
        let missing = err(target(&multi, &headers(None), "acme"));
        assert_eq!(missing.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(missing.kind, FailureKind::Conflict);
        let forged = err(target(&multi, &headers(Some("company-unknown")), "acme"));
        assert_eq!(forged.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged.kind, FailureKind::Conflict);
        let mut duplicate = headers(Some("company-1"));
        duplicate.append(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-2"),
        );
        let duplicate = err(target(&multi, &duplicate, "acme"));
        assert_eq!(duplicate.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn selection_404s_unknown_host_or_slug() {
        let known = state(vec![metric_target("company-1")]);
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
