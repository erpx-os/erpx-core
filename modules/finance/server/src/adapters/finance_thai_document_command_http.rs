//! Owner-local HTTP ingress for the native Finance Thai document
//! commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/invoices/{id}/issue-thai-tax-invoice` (201),
//! `POST finance/thai-documents/{id}/changes` (201) and
//! `POST finance/thai-document-changes/{id}/decide` (200).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body,
//! schema-valid input, then the `Idempotency-Key` gate
//! (`needCommand`). The Account session, tax permissions, the
//! `finance.tax` purchase decision, cross-owner ports and the
//! serializable owner unit (including
//! `lock_finance_thai_document_command_sources` and the command
//! services in `finance_thai_document_command`) remain
//! composition responsibilities supplied through the backend
//! trait.
use super::finance_thai_document_command::{
    ThaiDocumentChangeInput, ThaiDocumentChangeResult, ThaiDocumentDecisionInput,
    ThaiDocumentDecisionResult, ThaiInvoiceIssueInput, ThaiTaxInvoiceIssueResult,
    validate_thai_change_input, validate_thai_decision_input, validate_thai_issue_input,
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

pub type FinanceThaiDocumentCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceThaiDocumentCommandResponse<T> {
    pub data: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinanceThaiDocumentCommandOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

pub struct FinanceThaiDocumentIssueRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub invoice_id: &'a str,
    pub input: ThaiInvoiceIssueInput,
}

pub struct FinanceThaiDocumentChangeRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub document_id: &'a str,
    pub input: ThaiDocumentChangeInput,
}

pub struct FinanceThaiDocumentDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub change_id: &'a str,
    pub input: ThaiDocumentDecisionInput,
}

/// Composition-owned session, authority, ports and owner-unit adapter.
pub trait FinanceThaiDocumentCommandHttpBackend: Send + Sync {
    fn issue_tax_invoice<'a>(
        &'a self,
        request: FinanceThaiDocumentIssueRequest<'a>,
    ) -> FinanceThaiDocumentCommandHttpFuture<'a, ThaiTaxInvoiceIssueResult>;
    fn prepare_change<'a>(
        &'a self,
        request: FinanceThaiDocumentChangeRequest<'a>,
    ) -> FinanceThaiDocumentCommandHttpFuture<'a, ThaiDocumentChangeResult>;
    fn decide_change<'a>(
        &'a self,
        request: FinanceThaiDocumentDecideRequest<'a>,
    ) -> FinanceThaiDocumentCommandHttpFuture<'a, ThaiDocumentDecisionResult>;
}

pub struct FinanceThaiDocumentCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FinanceThaiDocumentCommandHttpBackend>,
}

pub struct FinanceThaiDocumentCommandHttpState {
    targets: BTreeMap<(String, String), FinanceThaiDocumentCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceThaiDocumentCommandHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn action_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Finance resource not found.",
    )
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

fn invalid_issue() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid Thai tax invoice issue.")
}

fn invalid_change() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid Thai document change.")
}

fn invalid_decision() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid Thai document decision.")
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

fn valid_origin(origin: &str, host: &str, policy: FinanceThaiDocumentCommandOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceThaiDocumentCommandOriginPolicy::NonProduction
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

fn bounded<T: Serialize>(
    body: &FinanceThaiDocumentCommandResponse<T>,
    status: StatusCode,
) -> Response {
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

impl FinanceThaiDocumentCommandHttpState {
    pub fn new(targets: Vec<FinanceThaiDocumentCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceThaiDocumentCommandOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceThaiDocumentCommandHttpTarget>,
        policy: FinanceThaiDocumentCommandOriginPolicy,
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
                    "FINANCE_THAI_DOCUMENT_COMMAND_HTTP_CONFIGURATION_INVALID",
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
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller Thai document request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    pub async fn issue_tax_invoice(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        invoice_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: ThaiInvoiceIssueInput =
                serde_json::from_value(value).map_err(|_| invalid_issue())?;
            validate_thai_issue_input(&input).map_err(|_| invalid_issue())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .issue_tax_invoice(FinanceThaiDocumentIssueRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    invoice_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceThaiDocumentCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    pub async fn prepare_change(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        document_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: ThaiDocumentChangeInput =
                serde_json::from_value(value).map_err(|_| invalid_change())?;
            validate_thai_change_input(&input).map_err(|_| invalid_change())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_change(FinanceThaiDocumentChangeRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    document_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceThaiDocumentCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    pub async fn decide_change(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        change_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            if action != "decide" {
                return Err(action_not_found());
            }
            let input: ThaiDocumentDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decision())?;
            validate_thai_decision_input(&input).map_err(|_| invalid_decision())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide_change(FinanceThaiDocumentDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    change_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceThaiDocumentCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }
}

async fn issue_handler(
    State(state): State<Arc<FinanceThaiDocumentCommandHttpState>>,
    Path((slug, invoice_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .issue_tax_invoice(&headers, &slug, &invoice_id, request)
        .await
}

async fn change_handler(
    State(state): State<Arc<FinanceThaiDocumentCommandHttpState>>,
    Path((slug, document_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .prepare_change(&headers, &slug, &document_id, request)
        .await
}

async fn decide_handler(
    State(state): State<Arc<FinanceThaiDocumentCommandHttpState>>,
    Path((slug, change_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_change(&headers, &slug, &change_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_thai_document_command_http_router(
    targets: Vec<FinanceThaiDocumentCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_thai_document_command_http_router_with_origin_policy(
        targets,
        FinanceThaiDocumentCommandOriginPolicy::Production,
    )
}

pub fn finance_thai_document_command_http_router_with_origin_policy(
    targets: Vec<FinanceThaiDocumentCommandHttpTarget>,
    policy: FinanceThaiDocumentCommandOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceThaiDocumentCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/invoices/{invoice_id}/issue-thai-tax-invoice",
            post(issue_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/thai-documents/{document_id}/changes",
            post(change_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/thai-document-changes/{change_id}/{action}",
            post(decide_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "thai-document-command-1";
    const VALID_ISSUE: &[u8] = br#"{"expectedVersion":3,"payerIdentityId":"payer-1","payeeIdentityId":"payee-1","reason":"Issued for the September filing period."}"#;
    const VALID_CHANGE: &[u8] = br#"{"payerIdentityId":"payer-1","payeeIdentityId":"payee-1","issueDate":"2026-09-30","reason":"Corrects the payer branch address."}"#;
    const VALID_DECISION: &[u8] =
        br#"{"expectedVersion":1,"action":"approve","reason":"Verified corrected statutory evidence."}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceThaiDocumentCommandHttpBackend for Fake {
        fn issue_tax_invoice<'a>(
            &'a self,
            request: FinanceThaiDocumentIssueRequest<'a>,
        ) -> FinanceThaiDocumentCommandHttpFuture<'a, ThaiTaxInvoiceIssueResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("issue|{}", request.invoice_id));
                Ok(ThaiTaxInvoiceIssueResult {
                    id: format!("thai-document-{}", request.key.as_str()),
                    document_number: "VAT-2026-000001".to_owned(),
                    sha256: "abc".to_owned(),
                    status: "issued".to_owned(),
                })
            })
        }

        fn prepare_change<'a>(
            &'a self,
            request: FinanceThaiDocumentChangeRequest<'a>,
        ) -> FinanceThaiDocumentCommandHttpFuture<'a, ThaiDocumentChangeResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("change|{}", request.document_id));
                Ok(ThaiDocumentChangeResult {
                    id: format!("thai-document-change-{}", request.key.as_str()),
                    status: "draft".to_owned(),
                    version: 1,
                })
            })
        }

        fn decide_change<'a>(
            &'a self,
            request: FinanceThaiDocumentDecideRequest<'a>,
        ) -> FinanceThaiDocumentCommandHttpFuture<'a, ThaiDocumentDecisionResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}",
                    request.change_id, request.input.action
                ));
                Ok(ThaiDocumentDecisionResult {
                    id: request.change_id.to_owned(),
                    status: "issued".to_owned(),
                    version: request.input.expected_version + 1,
                    replacement_document_id: Some("thai-document-2".to_owned()),
                })
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router =
            finance_thai_document_command_http_router(vec![FinanceThaiDocumentCommandHttpTarget {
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

    fn request(
        route: &str,
        host: Option<&str>,
        origin: Option<&str>,
        key: Option<&str>,
        body: &[u8],
    ) -> Vec<u8> {
        let host = host.map_or_else(String::new, |value| format!("Host: {value}\r\n"));
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        let key = key.map_or_else(String::new, |value| format!("Idempotency-Key: {value}\r\n"));
        let mut raw = format!(
            "POST {route} HTTP/1.1\r\n{host}{origin}{key}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        raw
    }

    #[tokio::test]
    async fn thai_document_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/invoices/inv-1/issue-thai-tax-invoice",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_ISSUE,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert_eq!(
            body,
            br#"{"data":{"id":"thai-document-thai-document-command-1","documentNumber":"VAT-2026-000001","sha256":"abc","status":"issued"}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/thai-documents/doc-1/changes",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_CHANGE,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(
            body,
            br#"{"data":{"id":"thai-document-change-thai-document-command-1","status":"draft","version":1}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/thai-document-changes/change-1/decide",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECISION,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"change-1","status":"issued","version":2,"replacementDocumentId":"thai-document-2"}}"#
        );

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["issue|inv-1", "change|doc-1", "decide|change-1|approve"]
        );
    }

    #[tokio::test]
    async fn thai_document_router_rejects_unknown_action_and_missing_key() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/thai-document-changes/change-1/publish",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECISION,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            br#"{"error":{"code":"NOT_FOUND","message":"Finance resource not found."}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/invoices/inv-1/issue-thai-tax-invoice",
                Some(HOST),
                Some(ORIGIN),
                None,
                VALID_ISSUE,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            br#"{"error":{"code":"IDEMPOTENCY_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn duplicate_target_configuration_fails_closed() {
        let target = || FinanceThaiDocumentCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(Fake::default()),
        };
        assert!(finance_thai_document_command_http_router(vec![target(), target()]).is_err());
    }
}
