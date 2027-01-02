use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type CustomerSalesSummaryHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CustomerSalesSummaryHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub customer_id: &'a str,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct CustomerSalesSummaryHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl CustomerSalesSummaryHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait CustomerSalesSummaryHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: CustomerSalesSummaryHttpReadRequest<'a>,
    ) -> CustomerSalesSummaryHttpFuture<'a, CustomerSalesSummaryHttpResponse>;
}

pub struct CustomerSalesSummaryHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub company_id: String,
    pub backend: Arc<dyn CustomerSalesSummaryHttpBackend>,
}

struct CustomerSalesSummaryHttpState {
    targets: BTreeMap<(String, String, String), CustomerSalesSummaryHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_SALES_SUMMARY_REQUEST_INVALID",
        "Use one bounded customer sales summary request.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_SALES_SUMMARY_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn customer_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_SALES_SUMMARY_CUSTOMER_INVALID",
        "Choose a customer available in this workspace.",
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

fn valid_customer(value: &str) -> bool {
    RecordId::new(value.to_owned()).is_ok()
        && value != "."
        && value != ".."
        && !value.contains(['/', '\\', '?', '#'])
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
    state: &'a CustomerSalesSummaryHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CustomerSalesSummaryHttpTarget, BusinessError> {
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

pub fn customer_sales_summary_http_router(
    targets: Vec<CustomerSalesSummaryHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/customers/{customer_id}/sales-summary",
            get(read_summary),
        )
        .with_state(Arc::new(CustomerSalesSummaryHttpState {
            targets: configured,
        })))
}

async fn read_summary(
    State(state): State<Arc<CustomerSalesSummaryHttpState>>,
    Path((slug, customer_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if !valid_customer(&customer_id) {
            return Err(customer_invalid());
        }
        if request.uri().query().is_some_and(|value| !value.is_empty()) {
            return Err(malformed());
        }
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        target
            .backend
            .read(CustomerSalesSummaryHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                customer_id: &customer_id,
                headers: &headers,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CustomerSalesSummaryHttpBackend, CustomerSalesSummaryHttpFuture,
        CustomerSalesSummaryHttpReadRequest, CustomerSalesSummaryHttpResponse,
        CustomerSalesSummaryHttpState, CustomerSalesSummaryHttpTarget, customer_sales_summary_http_router,
        target, valid_customer,
    };
    use erpx_platform_runtime_server::public::http_support::{
        HeaderMap, HeaderName, HeaderValue, header,
    };
    use erpx_platform_shared_server::public::{BusinessError, FailureKind};
    use std::sync::Arc;

    struct Probe;

    impl CustomerSalesSummaryHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            _request: CustomerSalesSummaryHttpReadRequest<'a>,
        ) -> CustomerSalesSummaryHttpFuture<'a, CustomerSalesSummaryHttpResponse> {
            Box::pin(async move {
                Ok(CustomerSalesSummaryHttpResponse {
                    data: serde_json::json!({}),
                    context: serde_json::json!({}),
                })
            })
        }
    }

    fn summary_target(company_id: &str) -> CustomerSalesSummaryHttpTarget {
        CustomerSalesSummaryHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: company_id.into(),
            backend: Arc::new(Probe),
        }
    }

    fn state(targets: Vec<CustomerSalesSummaryHttpTarget>) -> CustomerSalesSummaryHttpState {
        CustomerSalesSummaryHttpState {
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

    fn err(result: Result<&CustomerSalesSummaryHttpTarget, BusinessError>) -> BusinessError {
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
        assert!(customer_sales_summary_http_router(vec![summary_target("company-1")]).is_ok());
        assert!(
            customer_sales_summary_http_router(vec![
                summary_target("company-1"),
                summary_target("company-2"),
            ])
            .is_ok()
        );
        assert!(
            customer_sales_summary_http_router(vec![
                summary_target("company-1"),
                summary_target("company-1"),
            ])
            .is_err()
        );
        assert!(customer_sales_summary_http_router(vec![summary_target("")]).is_err());
    }

    #[test]
    fn selection_picks_exact_company_and_preserves_single_target_without_header() {
        let multi = state(vec![summary_target("company-1"), summary_target("company-2")]);
        assert_eq!(
            target(&multi, &headers(Some("company-2")), "acme")
                .unwrap()
                .company_id,
            "company-2"
        );
        let single = state(vec![summary_target("company-1")]);
        assert_eq!(
            target(&single, &headers(None), "acme").unwrap().company_id,
            "company-1"
        );
    }

    #[test]
    fn selection_fails_closed_on_ambiguous_missing_or_explicit_mismatch() {
        let multi = state(vec![summary_target("company-1"), summary_target("company-2")]);
        let missing = err(target(&multi, &headers(None), "acme"));
        assert_eq!(missing.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(missing.kind, FailureKind::Conflict);
        let forged = err(target(&multi, &headers(Some("company-unknown")), "acme"));
        assert_eq!(forged.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged.kind, FailureKind::Conflict);
        let single = state(vec![summary_target("company-1")]);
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
    }

    #[test]
    fn selection_404s_unknown_host_or_slug() {
        let known = state(vec![summary_target("company-1")]);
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

    #[test]
    fn customer_allows_decoded_unicode_space_and_percent() {
        for value in ["customer-1", "customer-é", "customer 1", "customer%1", " customer-1 "] {
            assert!(valid_customer(value), "{value:?}");
        }
    }

    #[test]
    fn customer_rejects_path_and_control_escapes() {
        for value in ["", ".", "..", "a/b", "a\\b", "a?b", "a#b", "a\u{1}b", "../admin"] {
            assert!(!valid_customer(value), "{value:?}");
        }
        assert!(!valid_customer(&"é".repeat(201)));
    }
}
