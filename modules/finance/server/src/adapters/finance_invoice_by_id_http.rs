use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceInvoiceByIdHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceInvoiceByIdHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub invoice_id: &'a str,
    pub headers: &'a HeaderMap,
}

pub trait FinanceInvoiceByIdHttpBackend: Send + Sync {
    fn invoice_by_id<'a>(
        &'a self,
        request: FinanceInvoiceByIdHttpRequest<'a>,
    ) -> FinanceInvoiceByIdHttpFuture<'a, Value>;
}

pub struct FinanceInvoiceByIdHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FinanceInvoiceByIdHttpBackend>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceInvoiceByIdOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceInvoiceByIdHttpState {
    targets: BTreeMap<(String, String), FinanceInvoiceByIdHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceInvoiceByIdHttpTarget,
    host: &'a str,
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

fn query_invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_INVOICE_QUERY_INVALID",
        "The invoice detail uses the invoice in the path without a query selector.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(query_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| query_invalid()))
        .transpose()
}

fn valid_origin(origin: &str, host: &str, policy: FinanceInvoiceByIdOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceInvoiceByIdOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn valid_invoice_id(invoice_id: &str) -> bool {
    !invoice_id.is_empty()
        && invoice_id.encode_utf16().count() <= 200
        && !invoice_id.chars().any(char::is_control)
}

fn parse_query(raw: Option<&str>) -> Result<(), BusinessError> {
    match raw {
        None | Some("") => Ok(()),
        Some(_) => Err(query_invalid()),
    }
}

fn status_code(kind: FailureKind) -> StatusCode {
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
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: impl serde::Serialize) -> Response {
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

impl FinanceInvoiceByIdHttpState {
    pub fn new(targets: Vec<FinanceInvoiceByIdHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceInvoiceByIdOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceInvoiceByIdHttpTarget>,
        policy: FinanceInvoiceByIdOriginPolicy,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || target.host.contains('/')
                || target.host.contains(':')
                || !valid_origin(&target.origin, &target.host, policy)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "FINANCE_INVOICE_BY_ID_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    pub async fn invoice_by_id(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        invoice_id: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .invoice_by_id_inner(headers, holding_slug, invoice_id, query_raw)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn invoice_by_id_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        invoice_id: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        if !valid_invoice_id(invoice_id) {
            return Err(missing());
        }
        target
            .target
            .backend
            .invoice_by_id(FinanceInvoiceByIdHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                invoice_id,
                headers,
            })
            .await
    }
}

async fn invoice_by_id_handler(
    State(state): State<Arc<FinanceInvoiceByIdHttpState>>,
    Path((slug, invoice_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .invoice_by_id(&parts.headers, &slug, &invoice_id, parts.uri.query())
        .await
}

pub fn finance_invoice_by_id_http_router(
    targets: Vec<FinanceInvoiceByIdHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_invoice_by_id_http_router_with_origin_policy(
        targets,
        FinanceInvoiceByIdOriginPolicy::Production,
    )
}

pub fn finance_invoice_by_id_http_router_with_origin_policy(
    targets: Vec<FinanceInvoiceByIdHttpTarget>,
    policy: FinanceInvoiceByIdOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceInvoiceByIdHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/invoices/{invoice_id}",
            get(invoice_by_id_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::to_bytes;
    use std::sync::Mutex;

    #[test]
    fn parse_query_accepts_only_the_empty_query() {
        assert!(parse_query(None).is_ok());
        assert!(parse_query(Some("")).is_ok());
        for raw in [
            "kind=receivable",
            "kind=sales",
            "companyId=company-1",
            "a=1&b=2",
        ] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(error.code, "FINANCE_INVOICE_QUERY_INVALID", "{raw}");
        }
    }

    #[test]
    fn valid_invoice_id_accepts_typical_ids_and_rejects_bad_ones() {
        assert!(valid_invoice_id("invoice-1"));
        assert!(!valid_invoice_id(""));
        assert!(!valid_invoice_id("invoice\n1"));
        assert!(!valid_invoice_id(&"x".repeat(201)));
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        struct Backend;
        impl FinanceInvoiceByIdHttpBackend for Backend {
            fn invoice_by_id<'a>(
                &'a self,
                _request: FinanceInvoiceByIdHttpRequest<'a>,
            ) -> FinanceInvoiceByIdHttpFuture<'a, Value> {
                Box::pin(async { Ok(serde_json::json!({})) })
            }
        }
        let target = || FinanceInvoiceByIdHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(Backend),
        };
        assert!(FinanceInvoiceByIdHttpState::new(vec![target()]).is_ok());
        let duplicate = match FinanceInvoiceByIdHttpState::new(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_INVOICE_BY_ID_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceInvoiceByIdHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_INVOICE_BY_ID_HTTP_CONFIGURATION_INVALID"
        );
    }

    struct FakeBackend {
        data: Value,
        error: Option<(FailureKind, &'static str, &'static str)>,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl FinanceInvoiceByIdHttpBackend for FakeBackend {
        fn invoice_by_id<'a>(
            &'a self,
            request: FinanceInvoiceByIdHttpRequest<'a>,
        ) -> FinanceInvoiceByIdHttpFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(request.invoice_id.to_owned());
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move { Ok(self.data.clone()) }),
            }
        }
    }

    fn invoice_object() -> Value {
        serde_json::json!({
            "id": "invoice-1",
            "kind": "receivable",
            "invoice_number": "INV-1",
            "party_name": "Acme",
        })
    }

    fn fake_target(backend: FakeBackend) -> FinanceInvoiceByIdHttpTarget {
        FinanceInvoiceByIdHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(backend),
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceInvoiceByIdHttpState {
        FinanceInvoiceByIdHttpState::new(vec![fake_target(backend)]).unwrap()
    }

    fn headers(host: Option<&str>, origin: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(host) = host {
            headers.insert("host", HeaderValue::from_str(host).unwrap());
        }
        if let Some(origin) = origin {
            headers.insert("origin", HeaderValue::from_str(origin).unwrap());
        }
        headers
    }

    async fn body_text(response: Response) -> (StatusCode, HeaderMap, String) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    const GOOD_HOST: Option<&str> = Some("acme.jesadakorn.com");
    const GOOD_ORIGIN: Option<&str> = Some("https://acme.jesadakorn.com");

    fn ok_backend(seen: Arc<Mutex<Vec<String>>>) -> FakeBackend {
        FakeBackend {
            data: invoice_object(),
            error: None,
            seen,
        }
    }

    #[test]
    fn router_constructs_and_rejects_duplicate_targets() {
        let backend = || FakeBackend {
            data: invoice_object(),
            error: None,
            seen: Arc::new(Mutex::new(Vec::new())),
        };
        assert!(finance_invoice_by_id_http_router(vec![fake_target(backend())]).is_ok());
        let duplicate = match finance_invoice_by_id_http_router(vec![
            fake_target(backend()),
            fake_target(backend()),
        ]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_INVOICE_BY_ID_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn success_pins_exact_body_headers_and_invoice_id() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let state = fake_state(ok_backend(seen.clone()));
        let (status, headers, body) = body_text(
            state
                .invoice_by_id(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", "invoice-1", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":{"id":"invoice-1","invoice_number":"INV-1","kind":"receivable","party_name":"Acme"}}"#
        );
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(seen.lock().unwrap().as_slice(), ["invoice-1"]);
    }

    #[tokio::test]
    async fn backend_invoice_not_found_propagates_exactly() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let state = fake_state(FakeBackend {
            data: invoice_object(),
            error: Some((
                FailureKind::NotFound,
                "INVOICE_NOT_FOUND",
                "Invoice not found in this company.",
            )),
            seen: seen.clone(),
        });
        let (status, _headers, body) = body_text(
            state
                .invoice_by_id(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", "missing-1", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            r#"{"error":{"code":"INVOICE_NOT_FOUND","message":"Invoice not found in this company."}}"#
        );
        assert_eq!(seen.lock().unwrap().as_slice(), ["missing-1"]);
    }

    #[tokio::test]
    async fn transport_errors_pin_exact_status_and_body() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let state = fake_state(ok_backend(seen.clone()));
        let cases = [
            (
                headers(None, GOOD_ORIGIN),
                "invoice-1",
                None,
                StatusCode::NOT_FOUND,
                r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
            ),
            (
                headers(GOOD_HOST, Some("https://other.example.com")),
                "invoice-1",
                None,
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#,
            ),
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "invoice-1",
                Some("kind=receivable"),
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"error":{"code":"FINANCE_INVOICE_QUERY_INVALID","message":"The invoice detail uses the invoice in the path without a query selector."}}"#,
            ),
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "",
                None,
                StatusCode::NOT_FOUND,
                r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
            ),
        ];
        for (request_headers, invoice_id, query, want_status, want_body) in cases {
            let (status, _headers, body) = body_text(
                state
                    .invoice_by_id(&request_headers, "acme", invoice_id, query)
                    .await,
            )
            .await;
            assert_eq!(status, want_status);
            assert_eq!(body, want_body);
        }
        assert!(seen.lock().unwrap().is_empty());
    }
}
