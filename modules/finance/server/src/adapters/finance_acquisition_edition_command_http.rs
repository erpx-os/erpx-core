//! Owner-local HTTP ingress for the native Finance
//! acquisition-edition commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/acquisition-editions` (201) and
//! `POST finance/acquisition-editions/{id}/approve|reject`
//! (200). Transport facts only, in retained handler order:
//! registered Host/Holding target, exact origin, bounded JSON
//! body, schema-valid input, then the `Idempotency-Key` gate
//! (`needCommand`). The Account session, the
//! `finance.write`/`finance.approve` permissions, the Holding
//! scope, the `finance.advanced` and per-source
//! `finance.accounting` history purchase decisions, Company
//! scope and the serializable owner unit (including
//! `lock_finance_acquisition_edition_command_sources` and the
//! command services in `finance_acquisition_edition_command`)
//! remain composition responsibilities supplied through the
//! backend trait; the router never mints a session, actor,
//! Company scope or permission. The origin policy reuses the
//! landed `FinanceBookWorkspaceOriginPolicy` (C2 book-rule /
//! dimension precedent): production admits only the exact
//! registered origin; non-production additionally admits the
//! local `:3443` origin on `.erpx.localhost` hosts.
use super::finance_acquisition_edition_command::{
    AcquisitionEditionDecisionInput, AcquisitionEditionInput,
    DecidedAcquisitionEditionResult, PreparedAcquisitionEditionResult, validate_acquisition_input,
    validate_decision_input,
};
use super::finance_book_workspace_http::FinanceBookWorkspaceOriginPolicy;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 1024 * 1024;

pub type FinanceAcquisitionEditionCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceAcquisitionEditionCommandResponse<T> {
    pub data: T,
}

pub struct FinanceAcquisitionEditionPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: AcquisitionEditionInput,
}

pub struct FinanceAcquisitionEditionDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub acquisition_id: &'a str,
    /// Validated literal: `approve` or `reject`.
    pub action: &'static str,
    pub input: AcquisitionEditionDecisionInput,
}

/// Composition-owned session, authority and owner-unit adapter.
/// The backend resolves the full selected WorkContext (including
/// the write/approve grants, the Holding scope, the advanced and per-source history purchase decisions and
/// the Company scope), locks the ownership-edition sources, and
/// runs the matching command service on that unit.
pub trait FinanceAcquisitionEditionCommandHttpBackend: Send + Sync {
    fn prepare<'a>(
        &'a self,
        request: FinanceAcquisitionEditionPrepareRequest<'a>,
    ) -> FinanceAcquisitionEditionCommandHttpFuture<'a, PreparedAcquisitionEditionResult>;
    fn decide<'a>(
        &'a self,
        request: FinanceAcquisitionEditionDecideRequest<'a>,
    ) -> FinanceAcquisitionEditionCommandHttpFuture<'a, DecidedAcquisitionEditionResult>;
}

pub struct FinanceAcquisitionEditionCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for
    /// example `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceAcquisitionEditionCommandHttpBackend>,
}

pub struct FinanceAcquisitionEditionCommandHttpState {
    targets: BTreeMap<(String, String), FinanceAcquisitionEditionCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceAcquisitionEditionCommandHttpTarget,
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

fn invalid_prepare() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the acquisition edition details.",
    )
}

fn invalid_decide() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the ownership edition decision.",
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

fn valid_origin(
    origin: &str,
    host: &str,
    policy: FinanceBookWorkspaceOriginPolicy,
) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceBookWorkspaceOriginPolicy::NonProduction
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
    // Retained TS answers 413 BODY_TOO_LARGE; no FailureKind maps to
    // 413, so this exact code pins the status (collection parity).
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
    body: &FinanceAcquisitionEditionCommandResponse<T>,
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

impl FinanceAcquisitionEditionCommandHttpState {
    pub fn new(
        targets: Vec<FinanceAcquisitionEditionCommandHttpTarget>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(
            targets,
            FinanceBookWorkspaceOriginPolicy::Production,
        )
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceAcquisitionEditionCommandHttpTarget>,
        policy: FinanceBookWorkspaceOriginPolicy,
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
                    "FINANCE_ACQUISITION_EDITION_COMMAND_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self { targets: configured })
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
        // Present-but-malformed keys keep the retained commit error.
        CommandKey::new(key).map_err(|_| key_invalid())
    }

    async fn read_value(&self, request: Request) -> Result<serde_json::Value, BusinessError> {
        let body = to_bytes(request.into_body(), BODY_LIMIT).await.map_err(|_| {
            BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller acquisition request.")
        })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    /// Exact prepare handler used by both the Router and owner tests.
    pub async fn prepare(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let object = value.as_object().ok_or_else(invalid_prepare)?;
            // Every schema field without a Zod default is required,
            // so a missing key must not default silently (Zod
            // rejects the absent field). `parentId` and
            // `parentVersion` are schema-optional;
            // `previousInterest`, `nciFairValue` and `deferredTax`
            // carry Zod defaults.
            if ![
                "ownershipId",
                "ownershipVersion",
                "acquisitionDate",
                "currency",
                "consideration",
                "nciMeasurement",
                "identifiableNetAssets",
                "cguReference",
                "reason",
            ]
            .iter()
            .all(|key| object.contains_key(*key))
            {
                return Err(invalid_prepare());
            }
            let input: AcquisitionEditionInput =
                serde_json::from_value(value).map_err(|_| invalid_prepare())?;
            validate_acquisition_input(&input).map_err(|_| invalid_prepare())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare(FinanceAcquisitionEditionPrepareRequest {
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
            Ok(data) => bounded(
                &FinanceAcquisitionEditionCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact decide handler used by both the Router and owner tests.
    pub async fn decide(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        acquisition_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_value(request).await?;
            let action = match action {
                "approve" => "approve",
                "reject" => "reject",
                _ => return Err(action_not_found()),
            };
            let object = value.as_object().ok_or_else(invalid_decide)?;
            if !["expectedVersion", "reason"]
                .iter()
                .all(|key| object.contains_key(*key))
            {
                return Err(invalid_decide());
            }
            let input: AcquisitionEditionDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decide())?;
            validate_decision_input(&input).map_err(|_| invalid_decide())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide(FinanceAcquisitionEditionDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    acquisition_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceAcquisitionEditionCommandResponse { data },
                StatusCode::OK,
            ),
            Err(error) => error_response(error),
        }
    }

}

async fn prepare_handler(
    State(state): State<Arc<FinanceAcquisitionEditionCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare(&headers, &slug, request).await
}

async fn decide_handler(
    State(state): State<Arc<FinanceAcquisitionEditionCommandHttpState>>,
    Path((slug, acquisition_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide(&headers, &slug, &acquisition_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native
/// API.
pub fn finance_acquisition_edition_command_http_router(
    targets: Vec<FinanceAcquisitionEditionCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_acquisition_edition_command_http_router_with_origin_policy(
        targets,
        FinanceBookWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_acquisition_edition_command_http_router_with_origin_policy(
    targets: Vec<FinanceAcquisitionEditionCommandHttpTarget>,
    policy: FinanceBookWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceAcquisitionEditionCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/acquisition-editions",
            post(prepare_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/acquisition-editions/{acquisition_id}/{action}",
            post(decide_handler),
        )
        .with_state(Arc::new(state)))
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::finance_acquisition_edition_command::AcquisitionCalculationResult;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "acquisition-edition-command-1";
    const PREPARE_ROUTE: &str = "/api/v1/holdings/acme/finance/acquisition-editions";
    const DECIDE_ROUTE: &str =
        "/api/v1/holdings/acme/finance/acquisition-editions/acquisition-1/approve";
    const UNKNOWN_ROUTE: &str =
        "/api/v1/holdings/acme/finance/acquisition-editions/acquisition-1/bogus";
    const VALID_PREPARE: &[u8] = br#"{"ownershipId":"ownership-1","ownershipVersion":2,"acquisitionDate":"2026-01-15","currency":"THB","consideration":"1200.00","nciMeasurement":"proportionate","identifiableNetAssets":"900.00","cguReference":"CGU-1","reason":"Register the acquisition terms"}"#;
    const VALID_DECIDE: &[u8] =
        br#"{"expectedVersion":1,"reason":"Independent current source approval"}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceAcquisitionEditionCommandHttpBackend for Fake {
        fn prepare<'a>(
            &'a self,
            request: FinanceAcquisitionEditionPrepareRequest<'a>,
        ) -> FinanceAcquisitionEditionCommandHttpFuture<'a, PreparedAcquisitionEditionResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "prepare|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.input.ownership_id,
                    request.input.nci_measurement,
                ));
                Ok(PreparedAcquisitionEditionResult {
                    id: "acquisition-1".to_owned(),
                    status: "draft".to_owned(),
                    version: 1,
                    calculation_run_id: "acquisition-calc-1".to_owned(),
                    result: AcquisitionCalculationResult {
                        goodwill: "300.00".to_owned(),
                        bargain_purchase: "0.00".to_owned(),
                        nci_closing: "0.00".to_owned(),
                        nci_profit_share: "0.00".to_owned(),
                        equity_method_closing: "0.00".to_owned(),
                        unrecognized_associate_loss: "0.00".to_owned(),
                    },
                })
            })
        }

        fn decide<'a>(
            &'a self,
            request: FinanceAcquisitionEditionDecideRequest<'a>,
        ) -> FinanceAcquisitionEditionCommandHttpFuture<'a, DecidedAcquisitionEditionResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}|{}|{}",
                    request.key.as_str(),
                    request.acquisition_id,
                    request.action,
                    request.input.expected_version,
                ));
                Ok(DecidedAcquisitionEditionResult {
                    id: request.acquisition_id.to_owned(),
                    status: "approved".to_owned(),
                    version: i64::try_from(request.input.expected_version + 1).unwrap_or(i64::MAX),
                })
            })
        }

    }

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router =
            finance_acquisition_edition_command_http_router(vec![
                FinanceAcquisitionEditionCommandHttpTarget {
                    host: HOST.into(),
                    holding_slug: "acme".into(),
                    origin: ORIGIN.into(),
                    backend: fake,
                },
            ])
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

    #[test]
    fn router_constructs_and_rejects_bad_targets() {
        fn target() -> FinanceAcquisitionEditionCommandHttpTarget {
            FinanceAcquisitionEditionCommandHttpTarget {
                host: "acme.jesadakorn.com".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.jesadakorn.com".to_owned(),
                backend: Arc::new(Fake::default()),
            }
        }
        assert!(finance_acquisition_edition_command_http_router(vec![target()]).is_ok());
        let duplicate = match finance_acquisition_edition_command_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_ACQUISITION_EDITION_COMMAND_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn prepare_and_decide_routes_serve_typed_results() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let (status, head, body) = http_raw(
            addr,
            &request(PREPARE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_PREPARE),
        )
        .await;
        assert_eq!(status, 201);
        assert_secured(&head);
        assert_eq!(
            String::from_utf8_lossy(&body),
            r#"{"data":{"id":"acquisition-1","status":"draft","version":1,"calculationRunId":"acquisition-calc-1","result":{"goodwill":"300.00","bargainPurchase":"0.00","nciClosing":"0.00","nciProfitShare":"0.00","equityMethodClosing":"0.00","unrecognizedAssociateLoss":"0.00"}}}"#
        );
        let (status, head, body) = http_raw(
            addr,
            &request(DECIDE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 200);
        assert_secured(&head);
        assert_eq!(
            String::from_utf8_lossy(&body),
            r#"{"data":{"id":"acquisition-1","status":"approved","version":2}}"#
        );
        let seen = fake.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].starts_with("prepare|acme.example.com|acme|"));
        assert!(seen[0].contains("|ownership-1|proportionate"));
        assert!(seen[1].starts_with("decide|"));
        assert!(seen[1].contains("|acquisition-1|approve|"));
    }

    #[tokio::test]
    async fn transport_gates_match_retained_order() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let (status, _, body) = http_raw(
            addr,
            &request(PREPARE_ROUTE, Some(HOST), Some(ORIGIN), None, VALID_PREPARE),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            String::from_utf8_lossy(&body),
            exact_error("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
        );
        let (status, _, body) = http_raw(
            addr,
            &request(
                PREPARE_ROUTE,
                Some(HOST),
                Some("https://evil.example.com"),
                Some(KEY),
                VALID_PREPARE,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            String::from_utf8_lossy(&body),
            exact_error("ORIGIN_FORBIDDEN", "Use the application origin.")
        );
        let (status, _, body) = http_raw(
            addr,
            &request(UNKNOWN_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            String::from_utf8_lossy(&body),
            exact_error("NOT_FOUND", "Finance resource not found.")
        );
        let (status, _, body) = http_raw(
            addr,
            &request(PREPARE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), br#"{"ownershipId":"ownership-1"}"#),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            String::from_utf8_lossy(&body),
            exact_error("VALIDATION_FAILED", "Review the acquisition edition details.")
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }
}
