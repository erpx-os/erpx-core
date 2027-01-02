//! Owner-local HTTP ingress for the native Finance
//! released-payment export.
//!
//! Canonical public successor of the retained TS catch-all
//! arm `POST finance/payments/export` (200). Transport facts
//! only, in retained handler order: registered Host/Holding
//! target, exact origin, bounded JSON body, selection
//! validation, then the `Idempotency-Key` gate
//! (`needCommand`). The Account session, permissions,
//! purchase decision and the serializable owner unit
//! (including `lock_finance_payment_export_sources` and the
//! command service in `finance_payment_export`) remain
//! composition responsibilities supplied through the backend
//! trait; the router never mints a session or actor.
use super::finance_payment_export::{
    PaymentExportInput, PaymentExportResult, validate_payment_export_input,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type FinancePaymentExportHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinancePaymentExportResponse<T> {
    pub data: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinancePaymentExportOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

pub struct FinancePaymentExportRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: PaymentExportInput,
}

/// Composition-owned session, authority and owner-unit adapter.
pub trait FinancePaymentExportHttpBackend: Send + Sync {
    fn export<'a>(
        &'a self,
        request: FinancePaymentExportRequest<'a>,
    ) -> FinancePaymentExportHttpFuture<'a, PaymentExportResult>;
}

pub struct FinancePaymentExportHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FinancePaymentExportHttpBackend>,
}

pub struct FinancePaymentExportHttpState {
    targets: BTreeMap<(String, String), FinancePaymentExportHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinancePaymentExportHttpTarget,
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

fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Request body must be valid JSON.")
}

fn selection_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Select released payments.")
}

fn key_required() -> BusinessError {
    BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn key_invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Use one unambiguous request header value.",
        ));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| BusinessError::invalid("VALIDATION_FAILED", "Use a valid header."))
        })
        .transpose()
}

fn valid_origin(origin: &str, host: &str, policy: FinancePaymentExportOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinancePaymentExportOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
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
    let status = if error.code == "BODY_TOO_LARGE" {
        StatusCode::PAYLOAD_TOO_LARGE
    } else {
        status_code(error.kind)
    };
    (
        status,
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded<T: Serialize>(body: &FinancePaymentExportResponse<T>, status: StatusCode) -> Response {
    let mut response = (status, Json(body)).into_response();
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

impl FinancePaymentExportHttpState {
    pub fn new(targets: Vec<FinancePaymentExportHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinancePaymentExportOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinancePaymentExportHttpTarget>,
        policy: FinancePaymentExportOriginPolicy,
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
                    "FINANCE_PAYMENT_EXPORT_HTTP_CONFIGURATION_INVALID",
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
        if unique_header(headers, "origin")?.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    fn command_key(&self, headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(key_required)?;
        CommandKey::new(key).map_err(|_| key_invalid())
    }

    async fn read_input(&self, request: Request) -> Result<serde_json::Value, BusinessError> {
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller payment request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    pub async fn export(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let payment_ids = value
                .get("paymentIds")
                .and_then(serde_json::Value::as_array);
            let valid = payment_ids.is_some_and(|ids| {
                !ids.is_empty()
                    && ids
                        .iter()
                        .all(|id| id.as_str().is_some_and(|s| !s.is_empty()))
            });
            if !valid {
                return Err(selection_failed());
            }
            let input: PaymentExportInput =
                serde_json::from_value(value).map_err(|_| selection_failed())?;
            validate_payment_export_input(&input).map_err(|_| selection_failed())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .export(FinancePaymentExportRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinancePaymentExportResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }
}

async fn export_handler(
    State(state): State<Arc<FinancePaymentExportHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.export(&headers, &slug, request).await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_payment_export_http_router(
    targets: Vec<FinancePaymentExportHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_payment_export_http_router_with_origin_policy(
        targets,
        FinancePaymentExportOriginPolicy::Production,
    )
}

pub fn finance_payment_export_http_router_with_origin_policy(
    targets: Vec<FinancePaymentExportHttpTarget>,
    policy: FinancePaymentExportOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinancePaymentExportHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/payments/export",
            post(export_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "payment-export-1";
    const ROUTE: &str = "/api/v1/holdings/acme/finance/payments/export";

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinancePaymentExportHttpBackend for Fake {
        fn export<'a>(
            &'a self,
            request: FinancePaymentExportRequest<'a>,
        ) -> FinancePaymentExportHttpFuture<'a, PaymentExportResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("export|{}", request.input.payment_ids.len()));
                Ok(PaymentExportResult {
                    format: "csv".to_owned(),
                    rows: 1,
                    sha256: "abc".to_owned(),
                    content: "a,b".to_owned(),
                    settlement_required: true,
                })
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = finance_payment_export_http_router(vec![FinancePaymentExportHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: fake,
        }])
        .unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: &[u8]) -> (u16, String, Vec<u8>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw).await.unwrap();
        let mut bytes = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            match stream.read(&mut buf).await {
                Ok(0) => break,
                Ok(count) => bytes.extend_from_slice(&buf[..count]),
                Err(_) => break,
            }
        }
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_lowercase();
        let body = bytes
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map_or_else(Vec::new, |at| bytes[at + 4..].to_vec());
        (status, head, body)
    }

    fn request(key: Option<&str>, body: &[u8]) -> Vec<u8> {
        let key = key.map_or_else(String::new, |value| format!("Idempotency-Key: {value}\r\n"));
        let mut raw = format!(
            "POST {ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\n{key}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        raw
    }

    #[tokio::test]
    async fn export_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let (status, head, body) = http_raw(
            addr,
            &request(Some(KEY), br#"{"paymentIds":["pay-1","pay-2"]}"#),
        )
        .await;
        assert_eq!(status, 200);
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");
        assert_eq!(
            body,
            br#"{"data":{"format":"csv","rows":1,"sha256":"abc","content":"a,b","settlementRequired":true}}"#
        );
        assert_eq!(fake.seen.lock().unwrap().as_slice(), ["export|2"]);
    }

    #[tokio::test]
    async fn export_router_requires_selection_then_key() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, _head, body) =
            http_raw(addr, &request(Some(KEY), br#"{"paymentIds":[]}"#)).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            br#"{"error":{"code":"VALIDATION_FAILED","message":"Select released payments."}}"#
        );

        let (status, _head, body) = http_raw(addr, &request(None, br#"{"paymentIds":["pay-1"]}"#)).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            br#"{"error":{"code":"IDEMPOTENCY_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn duplicate_target_configuration_fails_closed() {
        let target = || FinancePaymentExportHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(Fake::default()),
        };
        assert!(finance_payment_export_http_router(vec![target(), target()]).is_err());
    }
}
