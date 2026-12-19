//! Owner-local HTTP ingress for the native Finance tax-identity commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/tax-identities` (201),
//! `POST finance/tax-identities/{id}` (200, edit) and
//! `POST finance/tax-identities/{id}/decide` (200).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body, schema-valid
//! input, then the `Idempotency-Key` gate (`needCommand`). The Account
//! session, permissions, Company scope, the purchase decision, Files
//! signature ports and the serializable owner unit (including
//! `lock_finance_tax_identity_command_sources` and the command service
//! in `finance_tax_identity_command`) remain composition
//! responsibilities supplied through the backend trait.
use super::finance_tax_identity_command::{
    TaxIdentityDecisionInput, TaxIdentityDecisionResult, TaxIdentityInput,
    TaxIdentityPrepareResult, validate_tax_identity_decision, validate_tax_identity_input,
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

pub type FinanceTaxIdentityCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceTaxIdentityCommandResponse<T> {
    pub data: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinanceTaxIdentityCommandOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

pub struct FinanceTaxIdentityPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub existing_id: Option<&'a str>,
    pub input: TaxIdentityInput,
}

pub struct FinanceTaxIdentityDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub identity_id: &'a str,
    pub input: TaxIdentityDecisionInput,
}

/// Composition-owned session, authority, ports and owner-unit adapter.
pub trait FinanceTaxIdentityCommandHttpBackend: Send + Sync {
    fn prepare<'a>(
        &'a self,
        request: FinanceTaxIdentityPrepareRequest<'a>,
    ) -> FinanceTaxIdentityCommandHttpFuture<'a, TaxIdentityPrepareResult>;
    fn decide<'a>(
        &'a self,
        request: FinanceTaxIdentityDecideRequest<'a>,
    ) -> FinanceTaxIdentityCommandHttpFuture<'a, TaxIdentityDecisionResult>;
}

pub struct FinanceTaxIdentityCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FinanceTaxIdentityCommandHttpBackend>,
}

pub struct FinanceTaxIdentityCommandHttpState {
    targets: BTreeMap<(String, String), FinanceTaxIdentityCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceTaxIdentityCommandHttpTarget,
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

fn invalid_identity() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the statutory identity details.",
    )
}

fn invalid_decision() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the tax identity decision details.",
    )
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

fn valid_origin(origin: &str, host: &str, policy: FinanceTaxIdentityCommandOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceTaxIdentityCommandOriginPolicy::NonProduction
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
    body: &FinanceTaxIdentityCommandResponse<T>,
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

impl FinanceTaxIdentityCommandHttpState {
    pub fn new(targets: Vec<FinanceTaxIdentityCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceTaxIdentityCommandOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceTaxIdentityCommandHttpTarget>,
        policy: FinanceTaxIdentityCommandOriginPolicy,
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
                    "FINANCE_TAX_IDENTITY_COMMAND_HTTP_CONFIGURATION_INVALID",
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
                BusinessError::invalid(
                    "BODY_TOO_LARGE",
                    "Use a smaller statutory identity request.",
                )
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    pub async fn prepare(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        existing_id: Option<&str>,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: TaxIdentityInput =
                serde_json::from_value(value).map_err(|_| invalid_identity())?;
            validate_tax_identity_input(&input).map_err(|_| invalid_identity())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare(FinanceTaxIdentityPrepareRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    existing_id,
                    input,
                })
                .await
        }
        .await;
        let status = if existing_id.is_some() {
            StatusCode::OK
        } else {
            StatusCode::CREATED
        };
        match outcome {
            Ok(data) => bounded(&FinanceTaxIdentityCommandResponse { data }, status),
            Err(error) => error_response(error),
        }
    }

    pub async fn decide(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        identity_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            if action != "decide" {
                return Err(action_not_found());
            }
            let input: TaxIdentityDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decision())?;
            validate_tax_identity_decision(&input).map_err(|_| invalid_decision())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide(FinanceTaxIdentityDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    identity_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceTaxIdentityCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }
}

async fn create_handler(
    State(state): State<Arc<FinanceTaxIdentityCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare(&headers, &slug, None, request).await
}

async fn edit_handler(
    State(state): State<Arc<FinanceTaxIdentityCommandHttpState>>,
    Path((slug, identity_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .prepare(&headers, &slug, Some(&identity_id), request)
        .await
}

async fn decide_handler(
    State(state): State<Arc<FinanceTaxIdentityCommandHttpState>>,
    Path((slug, identity_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide(&headers, &slug, &identity_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_tax_identity_command_http_router(
    targets: Vec<FinanceTaxIdentityCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_tax_identity_command_http_router_with_origin_policy(
        targets,
        FinanceTaxIdentityCommandOriginPolicy::Production,
    )
}

pub fn finance_tax_identity_command_http_router_with_origin_policy(
    targets: Vec<FinanceTaxIdentityCommandHttpTarget>,
    policy: FinanceTaxIdentityCommandOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceTaxIdentityCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/tax-identities",
            post(create_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/tax-identities/{identity_id}",
            post(edit_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/tax-identities/{identity_id}/{action}",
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
    const KEY: &str = "tax-identity-command-1";
    const VALID_PREPARE: &[u8] = br#"{"partyId":"party-1","legalName":"Acme Co","taxId":"0107555000007","address":"123 Road, Bangkok 10110","branchCode":"00000","entityKind":"domestic_company","effectiveFrom":"2025-01-01","effectiveTo":"2025-12-31","evidenceRef":"DBD affidavit reference","rulePackVersion":"TH-WHT-2026-10-03-r1"}"#;
    const VALID_DECISION: &[u8] =
        br#"{"expectedVersion":1,"action":"approve","reason":"Verified statutory evidence."}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceTaxIdentityCommandHttpBackend for Fake {
        fn prepare<'a>(
            &'a self,
            request: FinanceTaxIdentityPrepareRequest<'a>,
        ) -> FinanceTaxIdentityCommandHttpFuture<'a, TaxIdentityPrepareResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "prepare|{}|{}",
                    request.existing_id.unwrap_or("new"),
                    request.input.tax_id
                ));
                Ok(TaxIdentityPrepareResult {
                    id: request
                        .existing_id
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| format!("tax-identity-{}", request.key.as_str())),
                    status: "draft".to_owned(),
                    version: request.input.expected_version.unwrap_or(0) + 1,
                })
            })
        }

        fn decide<'a>(
            &'a self,
            request: FinanceTaxIdentityDecideRequest<'a>,
        ) -> FinanceTaxIdentityCommandHttpFuture<'a, TaxIdentityDecisionResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}",
                    request.identity_id, request.input.action
                ));
                Ok(TaxIdentityDecisionResult {
                    id: request.identity_id.to_owned(),
                    status: "approved".to_owned(),
                    version: request.input.expected_version + 1,
                    signature_sha256: None,
                })
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router =
            finance_tax_identity_command_http_router(vec![FinanceTaxIdentityCommandHttpTarget {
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

    fn assert_secured(head: &str) {
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");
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
    async fn tax_identity_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/tax-identities",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_PREPARE,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"tax-identity-tax-identity-command-1","status":"draft","version":1}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/tax-identities/tax-1/decide",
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
            br#"{"data":{"id":"tax-1","status":"approved","version":2,"signatureSha256":null}}"#
        );

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["prepare|new|0107555000007", "decide|tax-1|approve"]
        );
    }

    #[tokio::test]
    async fn tax_identity_router_transport_errors_pin_codes() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/tax-identities/tax-1/reopen",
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
                "/api/v1/holdings/acme/finance/tax-identities",
                Some(HOST),
                Some(ORIGIN),
                None,
                VALID_PREPARE,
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
        let target = || FinanceTaxIdentityCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(Fake::default()),
        };
        assert!(finance_tax_identity_command_http_router(vec![target(), target()]).is_err());
    }
}
