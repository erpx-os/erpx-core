//! Owner-local HTTP ingress for Platform Administration.
//!
//! Transport facts only: exact registered Platform Host, browser Origin,
//! idempotency, bounded JSON and business-error mapping. The composition
//! backend resolves the normal Account session, current Platform assignment and
//! Holding `erpx` scope before calling the owner application. The router never
//! mints a session, Platform role, Holding scope or permission.
use crate::domain::platform_operations::{
    PlatformResourceSlot, ProvisionHoldingInput, RecoverDeadLetterInput, RunHoldingMigrationInput,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Request, Response, Router, State,
    StatusCode, body::to_bytes, get, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Deserialize;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type PlatformHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RecoverDeadLetterRequest {
    holding_id: String,
    event_id: String,
    expected_attempts: i64,
    expected_last_error: Option<String>,
    reason: String,
}

/// The browser selects a configured slot by ID. The owner resolves its bindings.
#[derive(Clone, Debug)]
pub struct PublicProvisionHoldingInput {
    pub holding_id: String,
    pub slug: String,
    pub display_name: String,
    pub reason: String,
}

impl PublicProvisionHoldingInput {
    pub fn with_configured_slot(self, slot: &PlatformResourceSlot) -> ProvisionHoldingInput {
        ProvisionHoldingInput {
            holding_id: self.holding_id,
            slug: self.slug,
            display_name: self.display_name,
            reason: self.reason,
            write_binding: slot.write.clone(),
            read_binding: slot.read.clone(),
            files_binding: slot.files.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PublicProvisionHoldingCommand {
    body: Option<erpx_platform_runtime_server::public::http_support::body::Bytes>,
    origin: Result<bool, BusinessError>,
    key: Result<Option<String>, BusinessError>,
}

impl PublicProvisionHoldingCommand {
    /// Validate in the owner's authenticated command unit.
    pub fn parse(self) -> Result<(CommandKey, PublicProvisionHoldingInput), BusinessError> {
        let body = self
            .body
            .ok_or_else(|| malformed("BODY_TOO_LARGE", "Use a smaller Platform request."))?;
        let input = parse_public_provision(&body)?;
        let invalid = || {
            malformed(
                "NATIVE_PLATFORM_ADMIN_REQUEST_INVALID",
                "Review the Platform Administration request.",
            )
        };
        let key = self
            .key?
            .ok_or_else(invalid)
            .and_then(|key| CommandKey::new(key).map_err(|_| invalid()))?;
        if !self.origin? {
            return Err(invalid());
        }
        Ok((key, input))
    }
}

#[derive(Clone, Debug)]
pub enum PlatformHttpCommand {
    Provision(ProvisionHoldingInput),
    PublicProvision(PublicProvisionHoldingCommand),
    Recover {
        holding_id: String,
        input: RecoverDeadLetterInput,
    },
    Migrate(RunHoldingMigrationInput),
}

pub struct PlatformHttpReadRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub provision: bool,
}

pub struct PlatformHttpCommandRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub key: Option<&'a CommandKey>,
    pub command: PlatformHttpCommand,
}

#[derive(Clone, Debug)]
pub struct PlatformHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}
impl PlatformHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub struct PlatformBillingForecastRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub query: Option<&'a str>,
}

/// Composition-owned Account session, Platform role and owner-unit adapter.
pub trait PlatformHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: PlatformHttpReadRequest<'a>,
    ) -> PlatformHttpFuture<'a, PlatformHttpResponse>;
    fn supports_customer_billing_forecast(&self) -> bool {
        false
    }

    fn billing_forecast<'a>(
        &'a self,
        _request: PlatformBillingForecastRequest<'a>,
    ) -> PlatformHttpFuture<'a, serde_json::Value> {
        Box::pin(async { Err(forecast_unavailable()) })
    }

    fn command<'a>(
        &'a self,
        request: PlatformHttpCommandRequest<'a>,
    ) -> PlatformHttpFuture<'a, PlatformHttpResponse>;
}

pub struct PlatformHttpTarget {
    pub host: String,
    /// Exact browser origin for the registered Platform Holding, for example
    /// `https://erpx-internal.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn PlatformHttpBackend>,
}

pub struct PlatformHttpService {
    targets: BTreeMap<String, PlatformHttpTarget>,
}

struct PlatformHttpState {
    service: Arc<PlatformHttpService>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn forecast_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_BILLING_UNAVAILABLE",
        "The native Billing forecast is not configured.",
    )
}
fn malformed(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed(
            "PLATFORM_REQUEST_INVALID",
            "Use one unambiguous request header value.",
        ));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| malformed("PLATFORM_REQUEST_INVALID", "Use a valid request header."))
        })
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
                (1..=5).contains(&port.chars().count()) && port.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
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
fn bounded(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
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

impl PlatformHttpService {
    pub fn new(targets: Vec<PlatformHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || !valid_origin(&target.origin)
                || target.origin.strip_prefix("https://") != Some(target.host.as_str())
                || configured.insert(target.host.clone(), target).is_some()
            {
                return Err(malformed(
                    "PLATFORM_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Platform Host targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(&'a self, headers: &HeaderMap) -> Result<&'a PlatformHttpTarget, BusinessError> {
        let host = unique_header(headers, header::HOST)?.ok_or_else(missing)?;
        self.targets.get(host).ok_or_else(missing)
    }

    pub async fn read(&self, headers: &HeaderMap, provision: bool) -> Response {
        let target = match self.target(headers) {
            Ok(target) => target,
            Err(error) => return error_response(error),
        };
        match target
            .backend
            .read(PlatformHttpReadRequest {
                host: &target.host,
                headers,
                provision,
            })
            .await
        {
            Ok(reply) if provision => match reply.data.get("provisioning") {
                Some(data) => bounded(serde_json::json!({"data":data})),
                None => error_response(BusinessError::new(
                    FailureKind::Unavailable,
                    "PLATFORM_REPLY_INVALID",
                    "The Platform reply could not be rendered.",
                )),
            },
            Ok(reply) => bounded(reply.value()),
            Err(error) => error_response(error),
        }
    }

    fn forecast_target<'a>(
        &'a self,
        headers: &HeaderMap,
    ) -> Result<&'a PlatformHttpTarget, BusinessError> {
        let target = self.target(headers)?;
        if !target.backend.supports_customer_billing_forecast() {
            return Err(forecast_unavailable());
        }
        Ok(target)
    }

    pub async fn command(
        &self,
        headers: &HeaderMap,
        body: &[u8],
        operation: PlatformCommandOperation,
    ) -> Response {
        match self.command_result(headers, body, operation).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn public_provision(
        &self,
        headers: &HeaderMap,
        body: Option<erpx_platform_runtime_server::public::http_support::body::Bytes>,
    ) -> Response {
        let target = match self.target(headers) {
            Ok(target) => target,
            Err(error) => return error_response(error),
        };
        let command = PlatformHttpCommand::PublicProvision(PublicProvisionHoldingCommand {
            body,
            origin: unique_header(headers, header::ORIGIN)
                .map(|origin| origin == Some(target.origin.as_str())),
            key: unique_header(headers, HeaderName::from_static("idempotency-key"))
                .map(|value| value.map(str::to_owned)),
        });
        match target
            .backend
            .command(PlatformHttpCommandRequest {
                host: &target.host,
                headers,
                key: None,
                command,
            })
            .await
        {
            Ok(reply) => bounded(serde_json::json!({"data":reply.data})),
            Err(error) => error_response(error),
        }
    }

    async fn command_result(
        &self,
        headers: &HeaderMap,
        body: &[u8],
        operation: PlatformCommandOperation,
    ) -> Result<Response, BusinessError> {
        let target = self.target(headers)?;
        let origin = unique_header(headers, header::ORIGIN)?;
        if origin != Some(target.origin.as_str()) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = unique_header(headers, HeaderName::from_static("idempotency-key"))?
            .ok_or_else(|| malformed("COMMAND_KEY_REQUIRED", "Idempotency-Key is required."))
            .and_then(CommandKey::new)?;
        if !unique_header(headers, header::CONTENT_TYPE)?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(malformed(
                "PLATFORM_INPUT_INVALID",
                "Use a JSON Platform request body.",
            ));
        }
        if body.len() > BODY_LIMIT {
            return Err(malformed(
                "BODY_TOO_LARGE",
                "Use a smaller Platform request.",
            ));
        }
        let command = match operation {
            PlatformCommandOperation::Provision => {
                serde_json::from_slice::<ProvisionHoldingInput>(body)
                    .map(PlatformHttpCommand::Provision)
                    .map_err(|_| {
                        malformed(
                            "PLATFORM_INPUT_INVALID",
                            "Review the Holding provisioning request.",
                        )
                    })?
            }
            PlatformCommandOperation::Recover => {
                let request =
                    serde_json::from_slice::<RecoverDeadLetterRequest>(body).map_err(|_| {
                        malformed(
                            "PLATFORM_INPUT_INVALID",
                            "Review the failed job recovery request.",
                        )
                    })?;
                PlatformHttpCommand::Recover {
                    holding_id: request.holding_id,
                    input: RecoverDeadLetterInput {
                        event_id: request.event_id,
                        expected_attempts: request.expected_attempts,
                        expected_last_error: request.expected_last_error,
                        reason: request.reason,
                    },
                }
            }
            PlatformCommandOperation::Migrate => {
                serde_json::from_slice::<RunHoldingMigrationInput>(body)
                    .map(PlatformHttpCommand::Migrate)
                    .map_err(|_| {
                        malformed(
                            "PLATFORM_INPUT_INVALID",
                            "Review the Holding migration request.",
                        )
                    })?
            }
        };
        let reply = target
            .backend
            .command(PlatformHttpCommandRequest {
                host: &target.host,
                headers,
                key: Some(&key),
                command,
            })
            .await?;
        Ok(bounded(reply.value()))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlatformCommandOperation {
    Provision,
    Recover,
    Migrate,
}

pub fn platform_router(targets: Vec<PlatformHttpTarget>) -> Result<Router, BusinessError> {
    let service = Arc::new(PlatformHttpService::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/platform/billing/forecast",
            get(read_billing_forecast)
                .options(billing_forecast_options)
                .fallback(billing_forecast_method_not_allowed),
        )
        .route("/api/v1/platform/operations", get(read_operations))
        .route(
            "/api/v1/platform/operations/provision",
            get(read_provision)
                .post(provision)
                .options(provision_options)
                .fallback(provision_method_not_allowed),
        )
        .route(
            "/api/v1/platform/operations/recover",
            post(recover)
                .options(command_options)
                .fallback(command_method_not_allowed),
        )
        .route(
            "/api/v1/platform/operations/migrate",
            post(migrate)
                .options(command_options)
                .fallback(command_method_not_allowed),
        )
        .with_state(Arc::new(PlatformHttpState { service })))
}

async fn read_billing_forecast(
    State(state): State<Arc<PlatformHttpState>>,
    request: Request,
) -> Response {
    let target = match state.service.forecast_target(request.headers()) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    match target
        .backend
        .billing_forecast(PlatformBillingForecastRequest {
            host: &target.host,
            headers: request.headers(),
            query: request.uri().query(),
        })
        .await
    {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn billing_forecast_options(
    State(state): State<Arc<PlatformHttpState>>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = state.service.forecast_target(&headers) {
        return error_response(error);
    }
    (
        StatusCode::NO_CONTENT,
        [(header::ALLOW, "GET, HEAD, OPTIONS")],
    )
        .into_response()
}

async fn billing_forecast_method_not_allowed(
    State(state): State<Arc<PlatformHttpState>>,
    headers: HeaderMap,
) -> Response {
    match state.service.forecast_target(&headers) {
        Ok(_) => StatusCode::METHOD_NOT_ALLOWED.into_response(),
        Err(error) => error_response(error),
    }
}

async fn read_operations(
    State(state): State<Arc<PlatformHttpState>>,
    headers: HeaderMap,
) -> Response {
    state.service.read(&headers, false).await
}
async fn read_provision(
    State(state): State<Arc<PlatformHttpState>>,
    headers: HeaderMap,
) -> Response {
    state.service.read(&headers, true).await
}

async fn provision_options(
    State(state): State<Arc<PlatformHttpState>>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = state.service.target(&headers) {
        return error_response(error);
    }
    (
        StatusCode::NO_CONTENT,
        [(header::ALLOW, "GET, HEAD, OPTIONS, POST")],
    )
        .into_response()
}

async fn provision_method_not_allowed(
    State(state): State<Arc<PlatformHttpState>>,
    headers: HeaderMap,
) -> Response {
    match state.service.target(&headers) {
        Ok(_) => StatusCode::METHOD_NOT_ALLOWED.into_response(),
        Err(error) => error_response(error),
    }
}

async fn command_options(
    State(state): State<Arc<PlatformHttpState>>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = state.service.target(&headers) {
        return error_response(error);
    }
    (
        StatusCode::NO_CONTENT,
        [(header::ALLOW, "OPTIONS, POST")],
    )
        .into_response()
}

async fn command_method_not_allowed(
    State(state): State<Arc<PlatformHttpState>>,
    headers: HeaderMap,
) -> Response {
    match state.service.target(&headers) {
        Ok(_) => (
            StatusCode::METHOD_NOT_ALLOWED,
            [(header::ALLOW, "OPTIONS, POST")],
        )
            .into_response(),
        Err(error) => error_response(error),
    }
}

fn public_transport(headers: &HeaderMap) -> bool {
    matches!(
        unique_header(headers, HeaderName::from_static("x-erpx-api-transport")),
        Ok(Some("public"))
    )
}

fn js_space(character: char) -> bool {
    character == '\u{feff}' || (character.is_whitespace() && character != '\u{85}')
}

fn parse_public_provision(body: &[u8]) -> Result<PublicProvisionHoldingInput, BusinessError> {
    let value: serde_json::Value = serde_json::from_slice(body)
        .map_err(|_| malformed("INVALID_JSON", "Provide a provisioning command."))?;
    let object = value
        .as_object()
        .ok_or_else(|| malformed("COMMAND_REQUIRED", "Provide a provisioning command."))?;
    let text = |name| {
        let message = match object.get(name) {
            Some(serde_json::Value::String(value)) => return Ok(value.as_str()),
            Some(serde_json::Value::Null) => "Invalid input: expected string, received null",
            Some(serde_json::Value::Bool(_)) => "Invalid input: expected string, received boolean",
            Some(serde_json::Value::Number(_)) => "Invalid input: expected string, received number",
            Some(serde_json::Value::Array(_)) => "Invalid input: expected string, received array",
            Some(serde_json::Value::Object(_)) => "Invalid input: expected string, received object",
            None => "Invalid input: expected string, received undefined",
        };
        Err(malformed("VALIDATION_FAILED", message))
    };
    let holding = text("holdingId")?;
    if !(3..=24).contains(&holding.chars().count())
        || !holding
            .bytes()
            .all(|value| value.is_ascii_lowercase() || value.is_ascii_digit())
    {
        return Err(malformed(
            "VALIDATION_FAILED",
            "Invalid string: must match pattern /^[a-z0-9]{3,24}$/",
        ));
    }
    let slug = text("slug")?;
    if !(3..=40).contains(&slug.chars().count())
        || !slug.as_bytes()[0].is_ascii_lowercase()
        || !slug
            .bytes()
            .all(|value| value.is_ascii_lowercase() || value.is_ascii_digit() || value == b'-')
    {
        return Err(malformed(
            "VALIDATION_FAILED",
            "Invalid string: must match pattern /^[a-z][a-z0-9-]{2,39}$/",
        ));
    }
    let display = text("displayName")?.trim_matches(js_space);
    match display.chars().count() {
        0..2 => {
            return Err(malformed(
                "VALIDATION_FAILED",
                "Too small: expected string to have >=2 characters",
            ));
        }
        121.. => {
            return Err(malformed(
                "VALIDATION_FAILED",
                "Too big: expected string to have <=120 characters",
            ));
        }
        _ => {}
    }
    let reason = text("reason")?.trim_matches(js_space);
    match reason.chars().count() {
        0..10 => {
            return Err(malformed(
                "VALIDATION_FAILED",
                "Too small: expected string to have >=10 characters",
            ));
        }
        1001.. => {
            return Err(malformed(
                "VALIDATION_FAILED",
                "Too big: expected string to have <=1000 characters",
            ));
        }
        _ => {}
    }
    Ok(PublicProvisionHoldingInput {
        holding_id: holding.to_owned(),
        slug: slug.to_owned(),
        display_name: display.to_owned(),
        reason: reason.to_owned(),
    })
}

async fn provision(
    State(state): State<Arc<PlatformHttpState>>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if public_transport(&headers) {
        let body = to_bytes(request.into_body(), BODY_LIMIT).await.ok();
        return state.service.public_provision(&headers, body).await;
    }
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => {
            return error_response(malformed(
                "BODY_TOO_LARGE",
                "Use a smaller Platform request.",
            ));
        }
    };
    state
        .service
        .command(&headers, &body, PlatformCommandOperation::Provision)
        .await
}
async fn recover(
    State(state): State<Arc<PlatformHttpState>>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => {
            return error_response(malformed(
                "BODY_TOO_LARGE",
                "Use a smaller Platform request.",
            ));
        }
    };
    state
        .service
        .command(&headers, &body, PlatformCommandOperation::Recover)
        .await
}
async fn migrate(
    State(state): State<Arc<PlatformHttpState>>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => {
            return error_response(malformed(
                "BODY_TOO_LARGE",
                "Use a smaller Platform request.",
            ));
        }
    };
    state
        .service
        .command(&headers, &body, PlatformCommandOperation::Migrate)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<String>>,
        fail: bool,
    }
    impl PlatformHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            _: PlatformHttpReadRequest<'a>,
        ) -> PlatformHttpFuture<'a, PlatformHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push("read".into());
                if self.fail {
                    return Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "PLATFORM_OPERATIONS_UNAVAILABLE",
                        "Synthetic unavailable.",
                    ));
                }
                Ok(PlatformHttpResponse {
                    data: serde_json::json!({"provisioning":{"rows":[],"availableSlots":[]},"operations":{"holdings":[]}}),
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }
        fn command<'a>(
            &'a self,
            request: PlatformHttpCommandRequest<'a>,
        ) -> PlatformHttpFuture<'a, PlatformHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "command:{}:{:?}",
                    request.key.unwrap().as_str(),
                    request.command
                ));
                Ok(PlatformHttpResponse {
                    data: serde_json::json!({"id":"provisioning","version":2,"status":"active"}),
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("platform-http-key-01").unwrap()
    }

    #[test]
    fn target_configuration_requires_distinct_https_hosts() {
        let backend = Arc::new(Probe::default());
        let target = || PlatformHttpTarget {
            host: "erpx-internal.example.test".into(),
            origin: "https://erpx-internal.example.test".into(),
            backend: backend.clone(),
        };
        assert!(platform_router(vec![target()]).is_ok());
        assert!(platform_router(vec![target(), target()]).is_err());
        assert!(
            platform_router(vec![PlatformHttpTarget {
                origin: "http://erpx-internal.example.test".into(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            platform_router(vec![PlatformHttpTarget {
                host: "other.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    #[test]
    fn command_decoding_rejects_unknown_or_invalid_fields_before_the_backend() {
        let provision = serde_json::from_slice::<ProvisionHoldingInput>(
            br#"{"holdingId":"h004","slug":"northstar","displayName":"Northstar","writeBinding":"H004_DB","readBinding":"H004_READ_DB","filesBinding":"H004_FILES","reason":"Reviewed onboarding and verified health."}"#,
        );
        assert!(provision.is_ok());
        let unknown = serde_json::from_slice::<ProvisionHoldingInput>(
            br#"{"holdingId":"h004","slug":"northstar","displayName":"Northstar","writeBinding":"H004_DB","readBinding":"H004_READ_DB","filesBinding":"H004_FILES","reason":"Reviewed onboarding and verified health.","extra":true}"#,
        );
        assert!(unknown.is_err());
        let recovery = serde_json::from_slice::<RecoverDeadLetterRequest>(
            br#"{"holdingId":"h001","eventId":"platform-recovery-event","expectedAttempts":6,"expectedLastError":"PROJECTOR_TIMEOUT","reason":"Provider is healthy."}"#,
        );
        assert!(recovery.is_ok());
        let missing = serde_json::from_slice::<RecoverDeadLetterRequest>(
            br#"{"eventId":"platform-recovery-event","expectedAttempts":6,"reason":"Provider is healthy."}"#,
        );
        assert!(missing.is_err());
        let domain = serde_json::from_slice::<RecoverDeadLetterInput>(
            br#"{"eventId":"platform-recovery-event","expectedAttempts":6,"expectedLastError":"PROJECTOR_TIMEOUT","reason":"Provider is healthy."}"#,
        );
        assert!(domain.is_ok());
        let unknown = serde_json::from_slice::<RecoverDeadLetterRequest>(
            br#"{"holdingId":"h001","eventId":"platform-recovery-event","expectedAttempts":6,"expectedLastError":"PROJECTOR_TIMEOUT","reason":"Provider is healthy.","extra":true}"#,
        );
        assert!(unknown.is_err());
        let migration = serde_json::from_slice::<RunHoldingMigrationInput>(
            br#"{"holdingId":"h001","track":"holding-write","reason":"Apply the reviewed release schema."}"#,
        );
        assert!(migration.is_ok());
        let wrong_track = serde_json::from_slice::<RunHoldingMigrationInput>(
            br#"{"holdingId":"h001","track":"holding-read","reason":"Apply the reviewed release schema."}"#,
        );
        assert!(wrong_track.is_ok());
        let unknown = serde_json::from_slice::<RunHoldingMigrationInput>(
            br#"{"holdingId":"h001","track":"holding-write","reason":"Apply the reviewed release schema.","extra":true}"#,
        );
        assert!(unknown.is_err());
        assert_eq!(key().as_str(), "platform-http-key-01");
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
        let (status, _, body) = http_full(addr, raw).await;
        (status, body)
    }

    async fn http_full(
        addr: std::net::SocketAddr,
        raw: String,
    ) -> (u16, String, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let headers = text
            .split("\r\n\r\n")
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            headers,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    #[tokio::test]
    async fn actual_router_retains_target_origin_key_body_and_error_mapping() {
        let probe = Arc::new(Probe::default());
        let failing = Arc::new(Probe {
            seen: Mutex::new(Vec::new()),
            fail: true,
        });
        let router = platform_router(vec![
            PlatformHttpTarget {
                host: "erpx-internal.example.test".into(),
                origin: "https://erpx-internal.example.test".into(),
                backend: probe.clone(),
            },
            PlatformHttpTarget {
                host: "fail.example.test".into(),
                origin: "https://fail.example.test".into(),
                backend: failing,
            },
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let (status, body) = http(
            addr,
            "GET /api/v1/platform/operations HTTP/1.1\r\nHost: erpx-internal.example.test\r\nConnection: close\r\n\r\n".into(),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["provisioning"]["rows"], serde_json::json!([]));
        let (status, body) = http(
            addr,
            "GET /api/v1/platform/operations HTTP/1.1\r\nHost: fail.example.test\r\nConnection: close\r\n\r\n".into(),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "PLATFORM_OPERATIONS_UNAVAILABLE");
        let (status, _) = http(
            addr,
            "GET /api/v1/platform/operations HTTP/1.1\r\nHost: missing.example.test\r\nConnection: close\r\n\r\n".into(),
        )
        .await;
        assert_eq!(status, 404);

        let post = |host: &str, origin: &str, key: Option<&str>, content: &str, body: &str| {
            format!(
                "POST /api/v1/platform/operations/provision HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Type: {content}\r\n{}Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
                key.map(|key| format!("Idempotency-Key: {key}\r\n"))
                    .unwrap_or_default(),
                body.len()
            )
        };
        let provision = serde_json::json!({
            "holdingId":"h004","slug":"northstar","displayName":"Northstar",
            "writeBinding":"H004_DB","readBinding":"H004_READ_DB","filesBinding":"H004_FILES",
            "reason":"Reviewed onboarding and verified health."
        })
        .to_string();
        let (status, _) = http(
            addr,
            post(
                "erpx-internal.example.test",
                "https://erpx-internal.example.test",
                Some("platform-http-key-01"),
                "application/json",
                &provision,
            ),
        )
        .await;
        assert_eq!(status, 200);
        let (status, _) = http(
            addr,
            post(
                "erpx-internal.example.test",
                "https://erpx-internal.example.test",
                Some("platform-http-key-02"),
                "application/json",
                &provision,
            ),
        )
        .await;
        assert_eq!(status, 200);
        let migration = serde_json::json!({
            "holdingId":"h001","track":"holding-write",
            "reason":"Apply the reviewed release schema before enabling the next workflow."
        })
        .to_string();
        let (status, _) = http(
            addr,
            format!(
                "POST /api/v1/platform/operations/migrate HTTP/1.1\r\nHost: erpx-internal.example.test\r\nOrigin: https://erpx-internal.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: platform-http-migration-01\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{migration}",
                migration.len()
            ),
        )
        .await;
        assert_eq!(status, 200);
        let (status, body) = http(
            addr,
            post(
                "erpx-internal.example.test",
                "https://evil.example.test",
                Some("platform-http-key-03"),
                "application/json",
                &provision,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let (status, body) = http(
            addr,
            post(
                "erpx-internal.example.test",
                "https://erpx-internal.example.test",
                None,
                "application/json",
                &provision,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        let (status, body) = http(
            addr,
            post(
                "erpx-internal.example.test",
                "https://erpx-internal.example.test",
                Some("platform-http-key-03"),
                "text/plain",
                &provision,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "PLATFORM_INPUT_INVALID");
        let oversized = format!(r#"{{"reason":"{}"}}"#, "x".repeat(70_000));
        let (status, body) = http(
            addr,
            post(
                "erpx-internal.example.test",
                "https://erpx-internal.example.test",
                Some("platform-http-key-04"),
                "application/json",
                &oversized,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "BODY_TOO_LARGE");
        let seen = probe.seen.lock().unwrap().clone();
        assert!(seen.iter().any(|value| value == "read"));
        assert!(
            seen.iter()
                .any(|value| value.starts_with("command:platform-http-key-01"))
        );
        assert!(
            seen.iter()
                .any(|value| value.starts_with("command:platform-http-migration-01"))
        );
        assert!(
            seen.iter()
                .any(|value| value.contains("Migrate(RunHoldingMigrationInput"))
        );
        server.abort();
    }

    #[tokio::test]
    async fn recover_migrate_reject_non_post_methods_without_mutation() {
        let probe = Arc::new(Probe::default());
        let router = platform_router(vec![PlatformHttpTarget {
            host: "erpx-internal.example.test".into(),
            origin: "https://erpx-internal.example.test".into(),
            backend: probe.clone(),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let request = |method: &str, path: &str, host: &str| {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
            )
        };
        for path in [
            "/api/v1/platform/operations/recover",
            "/api/v1/platform/operations/migrate",
        ] {
            for method in ["GET", "HEAD", "PUT", "DELETE"] {
                let (status, headers, _) =
                    http_full(addr, request(method, path, "erpx-internal.example.test")).await;
                assert_eq!(status, 405, "{method} {path}");
                assert!(
                    headers.contains("allow: options, post"),
                    "{method} {path}: {headers}"
                );
            }
            let (status, headers, _) =
                http_full(addr, request("OPTIONS", path, "erpx-internal.example.test")).await;
            assert_eq!(status, 204, "OPTIONS {path}");
            assert!(
                headers.contains("allow: options, post"),
                "OPTIONS {path}: {headers}"
            );
            let (status, _, body) =
                http_full(addr, request("GET", path, "missing.example.test")).await;
            assert_eq!(status, 404, "GET {path} on a missing host");
            assert_eq!(body["error"]["code"], "NOT_FOUND");
            let (status, _, _) =
                http_full(addr, request("OPTIONS", path, "missing.example.test")).await;
            assert_eq!(status, 404, "OPTIONS {path} on a missing host");
        }
        assert_eq!(probe.seen.lock().unwrap().clone(), Vec::<String>::new());
        let recovery = serde_json::json!({
            "holdingId":"h001","eventId":"platform-recovery-event",
            "expectedAttempts":6,"expectedLastError":"PROJECTOR_TIMEOUT",
            "reason":"Provider is healthy."
        })
        .to_string();
        let (status, _) = http(
            addr,
            format!(
                "POST /api/v1/platform/operations/recover HTTP/1.1\r\nHost: erpx-internal.example.test\r\nOrigin: https://erpx-internal.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: platform-http-recovery-01\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{recovery}",
                recovery.len()
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(
            probe
                .seen
                .lock()
                .unwrap()
                .iter()
                .any(|value| value.starts_with("command:platform-http-recovery-01"))
        );
        server.abort();
    }

    struct ForecastProbe {
        supported: bool,
        fail: bool,
        calls: Mutex<Vec<String>>,
    }
    impl PlatformHttpBackend for ForecastProbe {
        fn read<'a>(
            &'a self,
            _: PlatformHttpReadRequest<'a>,
        ) -> PlatformHttpFuture<'a, PlatformHttpResponse> {
            Box::pin(async {
                Ok(PlatformHttpResponse {
                    data: serde_json::json!({"provisioning":{"rows":[],"availableSlots":[]},"operations":{"holdings":[]}}),
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }
        fn supports_customer_billing_forecast(&self) -> bool {
            self.supported
        }
        fn billing_forecast<'a>(
            &'a self,
            request: PlatformBillingForecastRequest<'a>,
        ) -> PlatformHttpFuture<'a, serde_json::Value> {
            self.calls.lock().unwrap().push(request.host.to_owned());
            Box::pin(async move {
                if self.fail {
                    return Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "PLATFORM_FORECAST_UNAVAILABLE",
                        "Synthetic unavailable.",
                    ));
                }
                Ok(serde_json::json!({"forecastMonth":"2026-10"}))
            })
        }
        fn command<'a>(
            &'a self,
            _: PlatformHttpCommandRequest<'a>,
        ) -> PlatformHttpFuture<'a, PlatformHttpResponse> {
            Box::pin(async {
                Ok(PlatformHttpResponse {
                    data: serde_json::json!({"id":"provisioning","version":2,"status":"active"}),
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }
    }

    #[tokio::test]
    async fn forecast_distinguishes_unknown_host_from_unconfigured_target() {
        let target = |host: &str, backend: Arc<ForecastProbe>| PlatformHttpTarget {
            host: host.into(),
            origin: format!("https://{host}"),
            backend,
        };
        let supported = Arc::new(ForecastProbe {
            supported: true,
            fail: false,
            calls: Mutex::new(Vec::new()),
        });
        let plain = Arc::new(ForecastProbe {
            supported: false,
            fail: false,
            calls: Mutex::new(Vec::new()),
        });
        let failing = Arc::new(ForecastProbe {
            supported: true,
            fail: true,
            calls: Mutex::new(Vec::new()),
        });
        let router = platform_router(vec![
            target("platform.example.test", supported.clone()),
            target("erpx-internal.example.test", supported.clone()),
            target("plain.example.test", plain.clone()),
            target("fail.example.test", failing.clone()),
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let request = |method: &str, host: &str| {
            format!("{method} /api/v1/platform/billing/forecast?holdingId=h001 HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
        };
        let (status, body) = http(addr, request("GET", "missing.example.test")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        let (status, body) = http(addr, request("GET", "plain.example.test")).await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "NATIVE_BILLING_UNAVAILABLE");
        let (status, _) = http(addr, request("OPTIONS", "missing.example.test")).await;
        assert_eq!(status, 404);
        let (status, body) = http(addr, request("OPTIONS", "plain.example.test")).await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "NATIVE_BILLING_UNAVAILABLE");
        let (status, body) = http(addr, request("POST", "plain.example.test")).await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "NATIVE_BILLING_UNAVAILABLE");
        let (status, body) = http(addr, request("GET", "platform.example.test")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["forecastMonth"], "2026-10");
        let (status, _) = http(addr, request("OPTIONS", "platform.example.test")).await;
        assert_eq!(status, 204);
        let (status, _) = http(addr, request("POST", "platform.example.test")).await;
        assert_eq!(status, 405);
        let (status, body) = http(addr, request("GET", "fail.example.test")).await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "PLATFORM_FORECAST_UNAVAILABLE");
        // HEAD is the `get` handler with the body stripped by the transport:
        // the status still distinguishes unknown (404) from a known target
        // without forecast support (503) from a supported target (200).
        let (status, _) = http(addr, request("HEAD", "missing.example.test")).await;
        assert_eq!(status, 404);
        let (status, _) = http(addr, request("HEAD", "plain.example.test")).await;
        assert_eq!(status, 503);
        let (status, _) = http(addr, request("HEAD", "platform.example.test")).await;
        assert_eq!(status, 200);
        // Non-GET/OPTIONS methods reach the fallback, which applies the same
        // target gate before reporting 405 for a supported target.
        let (status, body) = http(addr, request("POST", "missing.example.test")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        let (status, body) = http(addr, request("PUT", "plain.example.test")).await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "NATIVE_BILLING_UNAVAILABLE");
        let (status, _) = http(addr, request("PUT", "platform.example.test")).await;
        assert_eq!(status, 405);
        // The ERPX-internal registered target serves the forecast from the
        // same owner router when composition registers it with a supporting
        // backend; gateway host policy stays outside this owner boundary.
        let (status, body) = http(addr, request("GET", "erpx-internal.example.test")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["forecastMonth"], "2026-10");
        let (status, _) = http(addr, request("HEAD", "erpx-internal.example.test")).await;
        assert_eq!(status, 200);
        // The target gate runs before the backend: unknown and unsupported
        // targets never reach `billing_forecast`, and OPTIONS/405 responses
        // on a supported target do not invoke it either.
        assert_eq!(plain.calls.lock().unwrap().clone(), Vec::<String>::new());
        assert_eq!(
            failing.calls.lock().unwrap().clone(),
            vec!["fail.example.test".to_owned()]
        );
        assert_eq!(
            supported.calls.lock().unwrap().clone(),
            vec![
                "platform.example.test".to_owned(),
                "platform.example.test".to_owned(),
                "erpx-internal.example.test".to_owned(),
                "erpx-internal.example.test".to_owned(),
            ]
        );
        server.abort();
    }

    #[test]
    fn provision_text_bounds_count_unicode_scalars() {
        let body = |display_name: &str, reason: &str| {
            serde_json::json!({
                "holdingId": "h001",
                "slug": "northstar",
                "displayName": display_name,
                "reason": reason,
            })
            .to_string()
        };
        assert!(parse_public_provision(body(&"ก".repeat(120), &"ก".repeat(1000)).as_bytes()).is_ok());
        assert!(parse_public_provision(body(&"ก".repeat(121), &"ก".repeat(1000)).as_bytes()).is_err());
        assert!(parse_public_provision(body(&"😀".repeat(120), &"😀".repeat(1000)).as_bytes()).is_ok());
        assert!(parse_public_provision(body("Northstar", &"😀".repeat(9)).as_bytes()).is_err());
        assert!(parse_public_provision(body("Northstar", &"😀".repeat(10)).as_bytes()).is_ok());
        assert!(parse_public_provision(body("Northstar", &"ก".repeat(1001)).as_bytes()).is_err());
    }
}
