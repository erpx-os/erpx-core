//! Owner-local HTTP ingress for the native Finance
//! statement-package commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/statement-packages` (201) and
//! `POST finance/statement-packages/{id}/issue|reject|cancel`
//! (200). Transport facts only, in retained handler order:
//! registered Host/Holding target, exact origin, bounded JSON body,
//! schema-valid input (`.strict()` wire shapes), then the
//! `Idempotency-Key` gate (`needCommand`). The Account session,
//! `finance.write`/`finance.approve` permissions, the
//! `finance.accounting` purchase decision, Company scope and the
//! serializable owner unit (including
//! `lock_finance_statement_package_command_sources` and the command
//! service in `finance_statement_package`) remain composition
//! responsibilities supplied through the backend trait; the router
//! never mints a session, actor, Company scope or permission. The
//! body bound is 1 MiB: the retained schema admits 1,000
//! presentation rows and five 4,000-unit notes, which exceeds the
//! 64 KiB sibling bound (verify point VP-4 in the lane report).
use super::accounting_profiles_list_http::FinanceAccountingProfilesOriginPolicy;
use crate::domain::finance_statement_package::{
    DecidedStatementResult, PreparedStatementResult, ReportingDecisionInput,
    StatementPackageInput, validate_reporting_decision, validate_statement_input,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 1024 * 1024;

pub type FinanceStatementPackageHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceStatementPackageResponse<T> {
    pub data: T,
}

pub struct FinanceStatementPackagePrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: StatementPackageInput,
}

pub struct FinanceStatementPackageDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub package_id: &'a str,
    /// Validated literal: `issue`, `reject` or `cancel`.
    pub action: &'static str,
    pub input: ReportingDecisionInput,
}

/// Composition-owned session, authority and owner-unit adapter.
/// The backend resolves the full selected WorkContext (including
/// the write/approve grants, the accounting purchase decision and
/// the Company scope), locks the statement-package sources, and
/// runs the matching command service on that unit.
pub trait FinanceStatementPackageHttpBackend: Send + Sync {
    fn prepare<'a>(
        &'a self,
        request: FinanceStatementPackagePrepareRequest<'a>,
    ) -> FinanceStatementPackageHttpFuture<'a, PreparedStatementResult>;
    fn decide<'a>(
        &'a self,
        request: FinanceStatementPackageDecideRequest<'a>,
    ) -> FinanceStatementPackageHttpFuture<'a, DecidedStatementResult>;
}

pub struct FinanceStatementPackageHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for
    /// example `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceStatementPackageHttpBackend>,
}

pub struct FinanceStatementPackageHttpState {
    targets: BTreeMap<(String, String), FinanceStatementPackageHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceStatementPackageHttpTarget,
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
    BusinessError::invalid("VALIDATION_FAILED", "Review the statement package details.")
}

fn invalid_decide() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the statement decision.")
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

fn valid_origin(origin: &str, host: &str, policy: FinanceAccountingProfilesOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceAccountingProfilesOriginPolicy::NonProduction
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
    // 413, so this exact code pins the status (sibling parity).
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
    body: &FinanceStatementPackageResponse<T>,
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

impl FinanceStatementPackageHttpState {
    pub fn new(targets: Vec<FinanceStatementPackageHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceAccountingProfilesOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceStatementPackageHttpTarget>,
        policy: FinanceAccountingProfilesOriginPolicy,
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
                    "FINANCE_STATEMENT_PACKAGE_HTTP_CONFIGURATION_INVALID",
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
        // Present-but-malformed keys keep the retained commit error.
        CommandKey::new(key).map_err(|_| key_invalid())
    }

    async fn read_input(&self, request: Request) -> Result<serde_json::Value, BusinessError> {
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller statement package request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    /// Exact prepare handler used by both the Router and tests.
    pub async fn prepare(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: StatementPackageInput =
                serde_json::from_value(value).map_err(|_| invalid_prepare())?;
            validate_statement_input(&input).map_err(|_| invalid_prepare())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare(FinanceStatementPackagePrepareRequest {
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
                &FinanceStatementPackageResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact decide handler used by both the Router and tests.
    pub async fn decide(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        package_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let action = match action {
                "issue" => "issue",
                "reject" => "reject",
                "cancel" => "cancel",
                _ => return Err(action_not_found()),
            };
            let input: ReportingDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decide())?;
            validate_reporting_decision(&input).map_err(|_| invalid_decide())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide(FinanceStatementPackageDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    package_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceStatementPackageResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }
}

async fn prepare_handler(
    State(state): State<Arc<FinanceStatementPackageHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare(&headers, &slug, request).await
}

async fn decide_handler(
    State(state): State<Arc<FinanceStatementPackageHttpState>>,
    Path((slug, package_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide(&headers, &slug, &package_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_statement_package_http_router(
    targets: Vec<FinanceStatementPackageHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_statement_package_http_router_with_origin_policy(
        targets,
        FinanceAccountingProfilesOriginPolicy::Production,
    )
}

pub fn finance_statement_package_http_router_with_origin_policy(
    targets: Vec<FinanceStatementPackageHttpTarget>,
    policy: FinanceAccountingProfilesOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceStatementPackageHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/statement-packages",
            post(prepare_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/statement-packages/{package_id}/{action}",
            post(decide_handler),
        )
        .with_state(Arc::new(state)))
}
