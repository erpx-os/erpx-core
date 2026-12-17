//! Owner-local HTTP ingress for the native Finance AI commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `GET finance/ai` (200), `POST finance/ai/policy` (200),
//! `POST finance/ai/prepare` (202),
//! `POST finance/ai/{id}/dismiss` (200) and
//! `POST finance/ai/{id}/apply-draft` (200). Transport facts
//! only, in retained handler order: registered Host/Holding
//! target, exact origin, bounded JSON body, schema-valid
//! input, then the `Idempotency-Key` gate (`needCommand`).
//! The Account session, permissions, production-feature fact,
//! provider/snapshot ports and the serializable owner unit
//! (including `lock_finance_ai_command_sources` and the
//! command services in `finance_ai_command`) remain
//! composition responsibilities supplied through the backend
//! trait.
use super::finance_ai_command::{
    AiApplyInput, AiDecisionInput, AiDismissResult, AiPolicyInput, AiPolicyResult, AiPrepareInput,
    AiQueueResult, AiWorkspace, validate_ai_apply, validate_ai_decision, validate_ai_policy,
    validate_ai_prepare,
};
use super::finance_invoice_command::InvoiceDraftResult;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type FinanceAiCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceAiCommandResponse<T> {
    pub data: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinanceAiCommandOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

pub struct FinanceAiWorkspaceRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceAiPolicyRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: AiPolicyInput,
}

pub struct FinanceAiPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: AiPrepareInput,
}

pub struct FinanceAiProposalRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub proposal_id: &'a str,
    pub input: AiDecisionInput,
}

pub struct FinanceAiApplyRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub proposal_id: &'a str,
    pub input: AiApplyInput,
}

/// Composition-owned session, authority, ports and owner-unit adapter.
pub trait FinanceAiCommandHttpBackend: Send + Sync {
    fn workspace<'a>(
        &'a self,
        request: FinanceAiWorkspaceRequest<'a>,
    ) -> FinanceAiCommandHttpFuture<'a, AiWorkspace>;
    fn save_policy<'a>(
        &'a self,
        request: FinanceAiPolicyRequest<'a>,
    ) -> FinanceAiCommandHttpFuture<'a, AiPolicyResult>;
    fn prepare<'a>(
        &'a self,
        request: FinanceAiPrepareRequest<'a>,
    ) -> FinanceAiCommandHttpFuture<'a, AiQueueResult>;
    fn dismiss<'a>(
        &'a self,
        request: FinanceAiProposalRequest<'a>,
    ) -> FinanceAiCommandHttpFuture<'a, AiDismissResult>;
    fn apply_draft<'a>(
        &'a self,
        request: FinanceAiApplyRequest<'a>,
    ) -> FinanceAiCommandHttpFuture<'a, InvoiceDraftResult>;
}

pub struct FinanceAiCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FinanceAiCommandHttpBackend>,
}

pub struct FinanceAiCommandHttpState {
    targets: BTreeMap<(String, String), FinanceAiCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceAiCommandHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn action_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Finance AI action not found.",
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

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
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

fn valid_origin(origin: &str, host: &str, policy: FinanceAiCommandOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceAiCommandOriginPolicy::NonProduction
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

fn bounded<T: Serialize>(body: &FinanceAiCommandResponse<T>, status: StatusCode) -> Response {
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

impl FinanceAiCommandHttpState {
    pub fn new(targets: Vec<FinanceAiCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceAiCommandOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceAiCommandHttpTarget>,
        policy: FinanceAiCommandOriginPolicy,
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
                    "FINANCE_AI_COMMAND_HTTP_CONFIGURATION_INVALID",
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
            .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller AI request."))?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    pub async fn workspace(&self, headers: &HeaderMap, holding_slug: &str) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            target
                .target
                .backend
                .workspace(FinanceAiWorkspaceRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceAiCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }

    pub async fn save_policy(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: AiPolicyInput =
                serde_json::from_value(value).map_err(|_| invalid("Invalid Finance AI policy."))?;
            validate_ai_policy(&input).map_err(|_| invalid("Invalid Finance AI policy."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .save_policy(FinanceAiPolicyRequest {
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
            Ok(data) => bounded(&FinanceAiCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }

    pub async fn prepare(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: AiPrepareInput = serde_json::from_value(value)
                .map_err(|_| invalid("Invalid Finance AI preparation."))?;
            validate_ai_prepare(&input).map_err(|_| invalid("Invalid Finance AI preparation."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare(FinanceAiPrepareRequest {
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
            Ok(data) => bounded(&FinanceAiCommandResponse { data }, StatusCode::ACCEPTED),
            Err(error) => error_response(error),
        }
    }

    pub async fn proposal_action(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        proposal_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            if !matches!(action, "dismiss" | "apply-draft") {
                return Err(action_not_found());
            }
            let backend = &target.target.backend;
            if action == "dismiss" {
                let input: AiDecisionInput = serde_json::from_value(value)
                    .map_err(|_| invalid("Invalid Finance AI decision."))?;
                validate_ai_decision(&input)
                    .map_err(|_| invalid("Invalid Finance AI decision."))?;
                let key = self.command_key(headers)?;
                let dismissed = backend
                    .dismiss(FinanceAiProposalRequest {
                        host: target.host,
                        holding_slug: &target.target.holding_slug,
                        headers,
                        key: &key,
                        proposal_id,
                        input,
                    })
                    .await?;
                return serde_json::to_value(dismissed)
                    .map_err(|_| invalid("Invalid Finance AI decision."));
            }
            let input: AiApplyInput = serde_json::from_value(value)
                .map_err(|_| invalid("Invalid Finance AI draft application."))?;
            validate_ai_apply(&input)
                .map_err(|_| invalid("Invalid Finance AI draft application."))?;
            let key = self.command_key(headers)?;
            let applied = backend
                .apply_draft(FinanceAiApplyRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    proposal_id,
                    input,
                })
                .await?;
            serde_json::to_value(applied)
                .map_err(|_| invalid("Invalid Finance AI draft application."))
        }
        .await;
        match outcome {
            Ok(data) => {
                let mut response =
                    (StatusCode::OK, Json(serde_json::json!({"data": data}))).into_response();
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
            Err(error) => error_response(error),
        }
    }
}

async fn workspace_handler(
    State(state): State<Arc<FinanceAiCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.workspace(&headers, &slug).await
}

async fn policy_handler(
    State(state): State<Arc<FinanceAiCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.save_policy(&headers, &slug, request).await
}

async fn prepare_handler(
    State(state): State<Arc<FinanceAiCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare(&headers, &slug, request).await
}

async fn proposal_handler(
    State(state): State<Arc<FinanceAiCommandHttpState>>,
    Path((slug, proposal_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .proposal_action(&headers, &slug, &proposal_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_ai_command_http_router(
    targets: Vec<FinanceAiCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_ai_command_http_router_with_origin_policy(
        targets,
        FinanceAiCommandOriginPolicy::Production,
    )
}

pub fn finance_ai_command_http_router_with_origin_policy(
    targets: Vec<FinanceAiCommandHttpTarget>,
    policy: FinanceAiCommandOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceAiCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/ai",
            get(workspace_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/ai/policy",
            post(policy_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/ai/prepare",
            post(prepare_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/ai/{proposal_id}/{action}",
            post(proposal_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "ai-command-1";
    const VALID_POLICY: &[u8] = br#"{"expectedVersion":0,"enabled":true,"kinds":["invoice_review"],"dailyLimit":10,"monthlyLimit":100,"reason":"Guided document coding for the finance team."}"#;
    const VALID_PREPARE: &[u8] = br#"{"kind":"invoice_review","sourceId":"inv-1"}"#;
    const VALID_DISMISS: &[u8] =
        br#"{"expectedVersion":1,"reason":"No longer needed for this document."}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceAiCommandHttpBackend for Fake {
        fn workspace<'a>(
            &'a self,
            _request: FinanceAiWorkspaceRequest<'a>,
        ) -> FinanceAiCommandHttpFuture<'a, AiWorkspace> {
            Box::pin(async move {
                self.seen.lock().unwrap().push("workspace".to_owned());
                Ok(AiWorkspace {
                    policy: super::super::finance_ai_command::AiPolicyView {
                        enabled: true,
                        version: 1,
                        kinds: vec!["invoice_review".to_owned()],
                        timezone: "Asia/Bangkok".to_owned(),
                        daily_limit: 10,
                        monthly_limit: 100,
                        owner_name: Some("Finance Lead".to_owned()),
                        last_error: None,
                    },
                    can_manage: true,
                    can_write: true,
                    unavailable: None,
                    provider_model: Some("test-model".to_owned()),
                    proposals: Vec::new(),
                })
            })
        }

        fn save_policy<'a>(
            &'a self,
            request: FinanceAiPolicyRequest<'a>,
        ) -> FinanceAiCommandHttpFuture<'a, AiPolicyResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push("policy".to_owned());
                Ok(AiPolicyResult {
                    id: request
                        .headers
                        .get("x-test-company")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("company-1")
                        .to_owned(),
                    version: request.input.expected_version + 1,
                    enabled: request.input.enabled,
                })
            })
        }

        fn prepare<'a>(
            &'a self,
            request: FinanceAiPrepareRequest<'a>,
        ) -> FinanceAiCommandHttpFuture<'a, AiQueueResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("prepare|{}", request.input.source_id));
                Ok(AiQueueResult {
                    id: format!("finance-ai-{}", request.key.as_str()),
                    state: "queued".to_owned(),
                })
            })
        }

        fn dismiss<'a>(
            &'a self,
            request: FinanceAiProposalRequest<'a>,
        ) -> FinanceAiCommandHttpFuture<'a, AiDismissResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("dismiss|{}", request.proposal_id));
                Ok(AiDismissResult {
                    id: request.proposal_id.to_owned(),
                    state: "dismissed".to_owned(),
                    version: request.input.expected_version + 1,
                })
            })
        }

        fn apply_draft<'a>(
            &'a self,
            request: FinanceAiApplyRequest<'a>,
        ) -> FinanceAiCommandHttpFuture<'a, InvoiceDraftResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("apply|{}", request.proposal_id));
                Ok(InvoiceDraftResult {
                    id: "inv-1".to_owned(),
                    total: "107.00".to_owned(),
                    outstanding: "107.00".to_owned(),
                    status: "draft".to_owned(),
                    version: 3,
                })
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = finance_ai_command_http_router(vec![FinanceAiCommandHttpTarget {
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

    fn request(method: &str, route: &str, key: Option<&str>, body: &[u8]) -> Vec<u8> {
        let key = key.map_or_else(String::new, |value| format!("Idempotency-Key: {value}\r\n"));
        let mut raw = format!(
            "{method} {route} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\n{key}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        raw
    }

    #[tokio::test]
    async fn ai_router_pins_statuses_and_rejections() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, body) = http_raw(
            addr,
            &request("GET", "/api/v1/holdings/acme/finance/ai", None, b""),
        )
        .await;
        assert_eq!(status, 200);
        assert!(body.windows(15).any(|w| w == b"\"providerModel\""));

        let (status, body) = http_raw(
            addr,
            &request(
                "POST",
                "/api/v1/holdings/acme/finance/ai/policy",
                Some(KEY),
                VALID_POLICY,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"company-1","version":1,"enabled":true}}"#
        );

        let (status, body) = http_raw(
            addr,
            &request(
                "POST",
                "/api/v1/holdings/acme/finance/ai/prepare",
                Some(KEY),
                VALID_PREPARE,
            ),
        )
        .await;
        assert_eq!(status, 202);
        assert_eq!(
            body,
            br#"{"data":{"id":"finance-ai-ai-command-1","state":"queued"}}"#
        );

        let (status, body) = http_raw(
            addr,
            &request(
                "POST",
                "/api/v1/holdings/acme/finance/ai/prop-1/dismiss",
                Some(KEY),
                VALID_DISMISS,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"prop-1","state":"dismissed","version":2}}"#
        );

        let (status, body) = http_raw(
            addr,
            &request(
                "POST",
                "/api/v1/holdings/acme/finance/ai/prop-1/publish",
                Some(KEY),
                VALID_DISMISS,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            br#"{"error":{"code":"NOT_FOUND","message":"Finance AI action not found."}}"#
        );

        let (status, body) = http_raw(
            addr,
            &request(
                "POST",
                "/api/v1/holdings/acme/finance/ai/prepare",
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

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["workspace", "policy", "prepare|inv-1", "dismiss|prop-1"]
        );
    }

    #[test]
    fn duplicate_target_configuration_fails_closed() {
        let target = || FinanceAiCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(Fake::default()),
        };
        assert!(finance_ai_command_http_router(vec![target(), target()]).is_err());
    }
}
