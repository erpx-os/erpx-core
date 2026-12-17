//! Owner-local HTTP ingress for the retained payments-export stub.
//!
//! Canonical successor of the TS catch-all arm
//! `POST finance/payments/export`, which validates the selection and
//! then answers 503 `NATIVE_SERVICE_PAYMENT_ACTION_UNAVAILABLE`
//! ("This payment action is currently unavailable. Your draft is
//! retained.") — the standalone Payments workspace owns the real
//! action. Transport facts only, in retained handler order:
//! registered Host/Holding target, exact origin, bounded JSON body,
//! selection validation. The Account session (including the
//! `finance.read` POST gate) remains a composition responsibility:
//! this router never mints a session or actor.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode, post,
    serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

const BODY_LIMIT: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinancePaymentExportStubOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

pub struct FinancePaymentExportStubHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

pub struct FinancePaymentExportStubHttpState {
    targets: BTreeMap<(String, String), FinancePaymentExportStubHttpTarget>,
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

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_SERVICE_PAYMENT_ACTION_UNAVAILABLE",
        "This payment action is currently unavailable. Your draft is retained.",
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

fn valid_origin(origin: &str, host: &str, policy: FinancePaymentExportStubOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinancePaymentExportStubOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn error_response(error: BusinessError) -> Response {
    let status = if error.code == "BODY_TOO_LARGE" {
        StatusCode::PAYLOAD_TOO_LARGE
    } else {
        match error.kind {
            FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
            FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
            FailureKind::Forbidden => StatusCode::FORBIDDEN,
            FailureKind::NotFound => StatusCode::NOT_FOUND,
            FailureKind::Conflict => StatusCode::CONFLICT,
            FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        }
    };
    (
        status,
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

impl FinancePaymentExportStubHttpState {
    pub fn new(targets: Vec<FinancePaymentExportStubHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinancePaymentExportStubOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinancePaymentExportStubHttpTarget>,
        policy: FinancePaymentExportStubOriginPolicy,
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
                    "FINANCE_PAYMENT_EXPORT_STUB_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target(&self, headers: &HeaderMap, holding_slug: &str) -> Result<(), BusinessError> {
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
        Ok(())
    }

    pub async fn export(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            self.target(headers, holding_slug)?;
            let body = to_bytes(request.into_body(), BODY_LIMIT)
                .await
                .map_err(|_| {
                    BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller payment request.")
                })?;
            let value: serde_json::Value =
                serde_json::from_slice(&body).map_err(|_| invalid_json())?;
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
                return Err(BusinessError::invalid(
                    "VALIDATION_FAILED",
                    "Select released payments.",
                ));
            }
            Err(unavailable())
        }
        .await;
        match outcome {
            Ok(()) => unreachable!(),
            Err(error) => error_response(error),
        }
    }
}

async fn export_handler(
    State(state): State<Arc<FinancePaymentExportStubHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.export(&headers, &slug, request).await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_payment_export_stub_http_router(
    targets: Vec<FinancePaymentExportStubHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_payment_export_stub_http_router_with_origin_policy(
        targets,
        FinancePaymentExportStubOriginPolicy::Production,
    )
}

pub fn finance_payment_export_stub_http_router_with_origin_policy(
    targets: Vec<FinancePaymentExportStubHttpTarget>,
    policy: FinancePaymentExportStubOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinancePaymentExportStubHttpState::new_with_origin_policy(targets, policy)?;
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

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";

    async fn serve_router() -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router =
            finance_payment_export_stub_http_router(vec![FinancePaymentExportStubHttpTarget {
                host: HOST.into(),
                holding_slug: "acme".into(),
                origin: ORIGIN.into(),
            }])
            .unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: &[u8]) -> (u16, Vec<u8>) {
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
        let body = bytes
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map_or_else(Vec::new, |at| bytes[at + 4..].to_vec());
        (status, body)
    }

    fn request(body: &[u8]) -> Vec<u8> {
        let mut raw = format!(
            "POST /api/v1/holdings/acme/finance/payments/export HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        raw
    }

    #[tokio::test]
    async fn payments_export_stub_pins_503_and_validation() {
        let addr = serve_router().await;

        let (status, body) = http_raw(addr, &request(br#"{"paymentIds":["pay-1"]}"#)).await;
        assert_eq!(status, 503);
        assert_eq!(
            body,
            br#"{"error":{"code":"NATIVE_SERVICE_PAYMENT_ACTION_UNAVAILABLE","message":"This payment action is currently unavailable. Your draft is retained."}}"#
        );

        let (status, body) = http_raw(addr, &request(br#"{"paymentIds":[]}"#)).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            br#"{"error":{"code":"VALIDATION_FAILED","message":"Select released payments."}}"#
        );
    }

    #[test]
    fn duplicate_target_configuration_fails_closed() {
        let target = || FinancePaymentExportStubHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
        };
        assert!(finance_payment_export_stub_http_router(vec![target(), target()]).is_err());
    }
}
