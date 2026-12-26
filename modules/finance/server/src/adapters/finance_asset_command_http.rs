//! Owner-local HTTP ingress for the native Finance asset commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/assets` (201),
//! `POST finance/assets/{id}/edit|cancel|activate|depreciate` (200),
//! `POST finance/assets/{id}/disposals` (201) and
//! `POST finance/asset-disposals/{id}/post|cancel` (200).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body, schema-valid
//! input, then the `Idempotency-Key` gate (`needCommand`). The Account
//! session, the authority-port actor, permissions, the purchase
//! decision (with the retained alternative capabilities), Company
//! scope and the owner ports remain composition responsibilities
//! supplied through the backend trait; the router never mints a
//! session, actor, Company scope or permission.
use super::finance_asset_command::{
    AssetActivateInput, AssetCancelInput, AssetCreateInput, AssetDepreciateInput,
    AssetEditInputMirror, AssetPrepareDisposalInput,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type FinanceAssetCommandHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceAssetCommandResponse {
    pub data: Value,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinanceAssetCommandOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

pub struct FinanceAssetCreateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: AssetCreateInput,
}

pub struct FinanceAssetEditRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub asset_id: &'a str,
    pub input: AssetEditInputMirror,
}

pub struct FinanceAssetDecisionRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub asset_id: &'a str,
    /// Validated literal: `cancel` (asset) — disposal decisions use the
    /// disposal request instead.
    pub action: &'static str,
    pub input: AssetCancelInput,
}

pub struct FinanceAssetActivateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub asset_id: &'a str,
    pub input: AssetActivateInput,
}

pub struct FinanceAssetDepreciateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub asset_id: &'a str,
    pub input: AssetDepreciateInput,
}

pub struct FinanceAssetPrepareDisposalRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub asset_id: &'a str,
    pub input: AssetPrepareDisposalInput,
}

pub struct FinanceAssetDecideDisposalRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub disposal_id: &'a str,
    /// Validated literal: `post` or `cancel`.
    pub action: &'static str,
    pub input: AssetCancelInput,
}

/// Composition-owned session, authority, ports and owner-unit adapter.
pub trait FinanceAssetCommandHttpBackend: Send + Sync {
    fn create<'a>(
        &'a self,
        request: FinanceAssetCreateRequest<'a>,
    ) -> FinanceAssetCommandHttpFuture<'a>;
    fn edit<'a>(
        &'a self,
        request: FinanceAssetEditRequest<'a>,
    ) -> FinanceAssetCommandHttpFuture<'a>;
    fn cancel<'a>(
        &'a self,
        request: FinanceAssetDecisionRequest<'a>,
    ) -> FinanceAssetCommandHttpFuture<'a>;
    fn activate<'a>(
        &'a self,
        request: FinanceAssetActivateRequest<'a>,
    ) -> FinanceAssetCommandHttpFuture<'a>;
    fn depreciate<'a>(
        &'a self,
        request: FinanceAssetDepreciateRequest<'a>,
    ) -> FinanceAssetCommandHttpFuture<'a>;
    fn prepare_disposal<'a>(
        &'a self,
        request: FinanceAssetPrepareDisposalRequest<'a>,
    ) -> FinanceAssetCommandHttpFuture<'a>;
    fn decide_disposal<'a>(
        &'a self,
        request: FinanceAssetDecideDisposalRequest<'a>,
    ) -> FinanceAssetCommandHttpFuture<'a>;
}

pub struct FinanceAssetCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn FinanceAssetCommandHttpBackend>,
}

pub struct FinanceAssetCommandHttpState {
    targets: BTreeMap<(String, String), FinanceAssetCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceAssetCommandHttpTarget,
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

fn invalid_asset() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the fixed asset details.")
}

fn invalid_decision() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the fixed asset decision details.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceAssetCommandOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceAssetCommandOriginPolicy::NonProduction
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
    // Retained TS answers 413 BODY_TOO_LARGE; no FailureKind maps to 413.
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

fn bounded(body: &FinanceAssetCommandResponse, status: StatusCode) -> Response {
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

impl FinanceAssetCommandHttpState {
    pub fn new(targets: Vec<FinanceAssetCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceAssetCommandOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceAssetCommandHttpTarget>,
        policy: FinanceAssetCommandOriginPolicy,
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
                    "FINANCE_ASSET_COMMAND_HTTP_CONFIGURATION_INVALID",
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
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller fixed asset request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    pub async fn create(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: AssetCreateInput =
                serde_json::from_value(value).map_err(|_| invalid_asset())?;
            input
                .clone()
                .into_validated()
                .map_err(|_| invalid_asset())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create(FinanceAssetCreateRequest {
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
            Ok(data) => bounded(&FinanceAssetCommandResponse { data }, StatusCode::CREATED),
            Err(error) => error_response(error),
        }
    }

    pub async fn asset_action(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        asset_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            match action {
                "edit" => {
                    let input: AssetEditInputMirror =
                        serde_json::from_value(value).map_err(|_| invalid_asset())?;
                    input
                        .clone()
                        .into_validated()
                        .map_err(|_| invalid_asset())?;
                    let key = self.command_key(headers)?;
                    let data = target
                        .target
                        .backend
                        .edit(FinanceAssetEditRequest {
                            host: target.host,
                            holding_slug: &target.target.holding_slug,
                            headers,
                            key: &key,
                            asset_id,
                            input,
                        })
                        .await?;
                    Ok((data, StatusCode::OK))
                }
                "cancel" => {
                    let input: AssetCancelInput =
                        serde_json::from_value(value).map_err(|_| invalid_decision())?;
                    input
                        .clone()
                        .into_validated()
                        .map_err(|_| invalid_decision())?;
                    let key = self.command_key(headers)?;
                    let data = target
                        .target
                        .backend
                        .cancel(FinanceAssetDecisionRequest {
                            host: target.host,
                            holding_slug: &target.target.holding_slug,
                            headers,
                            key: &key,
                            asset_id,
                            action: "cancel",
                            input,
                        })
                        .await?;
                    Ok((data, StatusCode::OK))
                }
                "activate" => {
                    let input: AssetActivateInput =
                        serde_json::from_value(value).map_err(|_| invalid_asset())?;
                    input
                        .clone()
                        .into_validated()
                        .map_err(|_| invalid_asset())?;
                    let key = self.command_key(headers)?;
                    let data = target
                        .target
                        .backend
                        .activate(FinanceAssetActivateRequest {
                            host: target.host,
                            holding_slug: &target.target.holding_slug,
                            headers,
                            key: &key,
                            asset_id,
                            input,
                        })
                        .await?;
                    Ok((data, StatusCode::OK))
                }
                "depreciate" => {
                    let input: AssetDepreciateInput =
                        serde_json::from_value(value).map_err(|_| invalid_asset())?;
                    input
                        .clone()
                        .into_validated()
                        .map_err(|_| invalid_asset())?;
                    let key = self.command_key(headers)?;
                    let data = target
                        .target
                        .backend
                        .depreciate(FinanceAssetDepreciateRequest {
                            host: target.host,
                            holding_slug: &target.target.holding_slug,
                            headers,
                            key: &key,
                            asset_id,
                            input,
                        })
                        .await?;
                    Ok((data, StatusCode::OK))
                }
                "disposals" => {
                    let input: AssetPrepareDisposalInput =
                        serde_json::from_value(value).map_err(|_| invalid_asset())?;
                    input
                        .clone()
                        .into_validated()
                        .map_err(|_| invalid_asset())?;
                    let key = self.command_key(headers)?;
                    let data = target
                        .target
                        .backend
                        .prepare_disposal(FinanceAssetPrepareDisposalRequest {
                            host: target.host,
                            holding_slug: &target.target.holding_slug,
                            headers,
                            key: &key,
                            asset_id,
                            input,
                        })
                        .await?;
                    Ok((data, StatusCode::CREATED))
                }
                _ => Err(action_not_found()),
            }
        }
        .await;
        match outcome {
            Ok((data, status)) => bounded(&FinanceAssetCommandResponse { data }, status),
            Err(error) => error_response(error),
        }
    }

    pub async fn disposal_action(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        disposal_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let action: &'static str = match action {
                "post" => "post",
                "cancel" => "cancel",
                _ => return Err(action_not_found()),
            };
            let input: AssetCancelInput =
                serde_json::from_value(value).map_err(|_| invalid_decision())?;
            input
                .clone()
                .into_validated()
                .map_err(|_| invalid_decision())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide_disposal(FinanceAssetDecideDisposalRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    disposal_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceAssetCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }
}

async fn create_handler(
    State(state): State<Arc<FinanceAssetCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.create(&headers, &slug, request).await
}

async fn asset_action_handler(
    State(state): State<Arc<FinanceAssetCommandHttpState>>,
    Path((slug, asset_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .asset_action(&headers, &slug, &asset_id, &action, request)
        .await
}

async fn disposal_action_handler(
    State(state): State<Arc<FinanceAssetCommandHttpState>>,
    Path((slug, disposal_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .disposal_action(&headers, &slug, &disposal_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_asset_command_http_router(
    targets: Vec<FinanceAssetCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_asset_command_http_router_with_origin_policy(
        targets,
        FinanceAssetCommandOriginPolicy::Production,
    )
}

pub fn finance_asset_command_http_router_with_origin_policy(
    targets: Vec<FinanceAssetCommandHttpTarget>,
    policy: FinanceAssetCommandOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceAssetCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/assets",
            post(create_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/assets/{asset_id}/{action}",
            post(asset_action_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/asset-disposals/{disposal_id}/{action}",
            post(disposal_action_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "asset-command-1";
    const VALID_CREATE: &[u8] = br#"{"assetNumber":"A-1","name":"Generator","accountId":"acct-1","cost":"100.00","usefulLifeMonths":24,"inServiceDate":"2025-01-01"}"#;
    const VALID_DECISION: &[u8] = br#"{"expectedVersion":1,"reason":"Reviewed the asset."}"#;
    const VALID_DISPOSAL: &[u8] = br#"{"expectedVersion":2,"periodId":"period-1","entryDate":"2025-02-01","gainAccountId":"gain-1","lossAccountId":"loss-1","evidenceRef":"EV-1"}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceAssetCommandHttpBackend for Fake {
        fn create<'a>(
            &'a self,
            request: FinanceAssetCreateRequest<'a>,
        ) -> FinanceAssetCommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "create|{}|{}|{}",
                    request.key.as_str(),
                    request.input.asset_number,
                    request.input.cost
                ));
                Ok(
                    serde_json::json!({"id": format!("asset-{}", request.key.as_str()), "status": "draft", "version": 1}),
                )
            })
        }

        fn edit<'a>(
            &'a self,
            request: FinanceAssetEditRequest<'a>,
        ) -> FinanceAssetCommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "edit|{}|{}",
                    request.asset_id, request.input.expected_version
                ));
                Ok(
                    serde_json::json!({"id": request.asset_id, "status": "draft", "version": request.input.expected_version + 1}),
                )
            })
        }

        fn cancel<'a>(
            &'a self,
            request: FinanceAssetDecisionRequest<'a>,
        ) -> FinanceAssetCommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("cancel|{}|{}", request.asset_id, request.action));
                Ok(
                    serde_json::json!({"id": request.asset_id, "status": "retired", "version": request.input.expected_version + 1}),
                )
            })
        }

        fn activate<'a>(
            &'a self,
            request: FinanceAssetActivateRequest<'a>,
        ) -> FinanceAssetCommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "activate|{}|{}",
                    request.asset_id, request.input.offset_account_id
                ));
                Ok(
                    serde_json::json!({"id": request.asset_id, "status": "active", "version": request.input.expected_version + 1}),
                )
            })
        }

        fn depreciate<'a>(
            &'a self,
            request: FinanceAssetDepreciateRequest<'a>,
        ) -> FinanceAssetCommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "depreciate|{}|{}",
                    request.asset_id, request.input.period_id
                ));
                Ok(
                    serde_json::json!({"id": request.asset_id, "status": "active", "version": request.input.expected_version + 1}),
                )
            })
        }

        fn prepare_disposal<'a>(
            &'a self,
            request: FinanceAssetPrepareDisposalRequest<'a>,
        ) -> FinanceAssetCommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "disposals|{}|{}",
                    request.asset_id, request.input.gain_account_id
                ));
                Ok(
                    serde_json::json!({"id": format!("disposal-{}", request.key.as_str()), "status": "prepared", "version": 1}),
                )
            })
        }

        fn decide_disposal<'a>(
            &'a self,
            request: FinanceAssetDecideDisposalRequest<'a>,
        ) -> FinanceAssetCommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide-disposal|{}|{}",
                    request.disposal_id, request.action
                ));
                Ok(
                    serde_json::json!({"id": request.disposal_id, "status": if request.action == "post" { "posted" } else { "cancelled" }, "version": request.input.expected_version + 1}),
                )
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = finance_asset_command_http_router(vec![FinanceAssetCommandHttpTarget {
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
    async fn asset_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/assets",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_CREATE,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"asset-asset-command-1","status":"draft","version":1}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/assets/asset-1/disposals",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DISPOSAL,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(
            body,
            br#"{"data":{"id":"disposal-asset-command-1","status":"prepared","version":1}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/asset-disposals/disposal-1/post",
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
            br#"{"data":{"id":"disposal-1","status":"posted","version":2}}"#
        );

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "create|asset-command-1|A-1|100.00",
                "disposals|asset-1|gain-1",
                "decide-disposal|disposal-1|post",
            ]
        );
    }

    #[tokio::test]
    async fn asset_router_transport_errors_pin_codes() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/assets/asset-1/reopen",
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
                "/api/v1/holdings/acme/finance/assets",
                Some(HOST),
                Some(ORIGIN),
                None,
                VALID_CREATE,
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
        let target = || FinanceAssetCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(Fake::default()),
        };
        assert!(finance_asset_command_http_router(vec![target(), target()]).is_err());
    }
}
