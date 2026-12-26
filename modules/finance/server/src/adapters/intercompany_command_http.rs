//! Owner-local HTTP ingress for the native Finance intercompany commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/group-entities` (201),
//! `POST finance/intercompany` (201) and
//! `POST finance/intercompany/{id}/{match|settle|eliminate}` (200), and
//! `POST finance/intercompany-pairs` (201) and
//! `POST finance/intercompany-pairs/{id}/{confirm|reverse|reject}` (200).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body, schema-valid
//! input, then the `Idempotency-Key` gate (`needCommand`). The Account
//! session, `finance.write`/`finance.approve`/`finance.pay` permissions,
//! Holding scope, the `finance.advanced` purchase decision, the
//! enforced-history witness, the Company-money currency scale and the
//! serializable owner unit (including
//! `lock_intercompany_command_sources` and the command service in
//! `intercompany_command`) remain composition responsibilities supplied
//! through the backend trait; the router never mints a session, actor,
//! Holding scope or permission.
use super::accounting_profiles_list_http::FinanceAccountingProfilesOriginPolicy;
use super::intercompany_command::{
    GroupEntityCommandResult, GroupEntityInput, IntercompanyCommandResult,
    IntercompanyDecisionInput, IntercompanyPairCommandResult, IntercompanyPairInput,
    IntercompanyTransactionInput, validate_group_entity_input, validate_intercompany_create_input,
    validate_intercompany_decision_input, validate_pair_decision_input, validate_pair_input,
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

pub type FinanceIntercompanyCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceIntercompanyCommandResponse<T> {
    pub data: T,
}

pub struct FinanceGroupEntityCreateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: GroupEntityInput,
}

pub struct FinanceIntercompanyCreateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: IntercompanyTransactionInput,
}

pub struct FinanceIntercompanyDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub transaction_id: &'a str,
    /// Validated literal: `match`, `settle` or `eliminate`.
    pub action: &'static str,
    pub input: IntercompanyDecisionInput,
}

pub struct FinanceIntercompanyPairPrepareRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: IntercompanyPairInput,
}

pub struct FinanceIntercompanyPairDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub pair_id: &'a str,
    /// Validated literal: `confirm`, `reverse` or `reject`.
    pub action: &'static str,
    pub input: IntercompanyDecisionInput,
}

/// Composition-owned session, authority and owner-unit adapter. The
/// backend resolves the full selected WorkContext (including the
/// write/approve/pay grants, Holding scope, the `finance.advanced`
/// purchase decision, the enforced-history witness, the currency-scale
/// fact and the Company scope), locks the intercompany sources, and
/// runs the matching command service on that unit.
pub trait FinanceIntercompanyCommandHttpBackend: Send + Sync {
    fn create_group_entity<'a>(
        &'a self,
        request: FinanceGroupEntityCreateRequest<'a>,
    ) -> FinanceIntercompanyCommandHttpFuture<'a, GroupEntityCommandResult>;
    fn create_intercompany<'a>(
        &'a self,
        request: FinanceIntercompanyCreateRequest<'a>,
    ) -> FinanceIntercompanyCommandHttpFuture<'a, IntercompanyCommandResult>;
    fn decide_intercompany<'a>(
        &'a self,
        request: FinanceIntercompanyDecideRequest<'a>,
    ) -> FinanceIntercompanyCommandHttpFuture<'a, IntercompanyCommandResult>;
    fn prepare_pair<'a>(
        &'a self,
        request: FinanceIntercompanyPairPrepareRequest<'a>,
    ) -> FinanceIntercompanyCommandHttpFuture<'a, IntercompanyPairCommandResult>;
    fn decide_pair<'a>(
        &'a self,
        request: FinanceIntercompanyPairDecideRequest<'a>,
    ) -> FinanceIntercompanyCommandHttpFuture<'a, IntercompanyPairCommandResult>;
}

pub struct FinanceIntercompanyCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceIntercompanyCommandHttpBackend>,
}

pub struct FinanceIntercompanyCommandHttpState {
    targets: BTreeMap<(String, String), FinanceIntercompanyCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceIntercompanyCommandHttpTarget,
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
    // Retained TS answers 413 BODY_TOO_LARGE; no FailureKind maps to 413,
    // so this exact code pins the status (revenue-recognition parity).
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
    body: &FinanceIntercompanyCommandResponse<T>,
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

impl FinanceIntercompanyCommandHttpState {
    pub fn new(targets: Vec<FinanceIntercompanyCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceAccountingProfilesOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceIntercompanyCommandHttpTarget>,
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
                    "FINANCE_INTERCOMPANY_HTTP_CONFIGURATION_INVALID",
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
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller intercompany request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    /// Exact group-entity create handler used by the Router and tests.
    pub async fn create_group_entity(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: GroupEntityInput = serde_json::from_value(value)
                .map_err(|_| invalid("Group entity details are invalid."))?;
            validate_group_entity_input(&input)
                .map_err(|_| invalid("Group entity details are invalid."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create_group_entity(FinanceGroupEntityCreateRequest {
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
                &FinanceIntercompanyCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact intercompany create handler used by the Router and tests.
    pub async fn create_intercompany(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: IntercompanyTransactionInput = serde_json::from_value(value)
                .map_err(|_| invalid("Invalid intercompany transaction."))?;
            validate_intercompany_create_input(&input)
                .map_err(|_| invalid("Invalid intercompany transaction."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create_intercompany(FinanceIntercompanyCreateRequest {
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
                &FinanceIntercompanyCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact intercompany decide handler used by the Router and tests.
    pub async fn decide_intercompany(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        transaction_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let action = match action {
                "match" => "match",
                "settle" => "settle",
                "eliminate" => "eliminate",
                _ => return Err(action_not_found()),
            };
            let input: IntercompanyDecisionInput = serde_json::from_value(value)
                .map_err(|_| invalid("Intercompany decision evidence is required."))?;
            validate_intercompany_decision_input(&input)
                .map_err(|_| invalid("Intercompany decision evidence is required."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide_intercompany(FinanceIntercompanyDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    transaction_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceIntercompanyCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }

    /// Exact pair prepare handler used by the Router and tests.
    pub async fn prepare_pair(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: IntercompanyPairInput = serde_json::from_value(value)
                .map_err(|_| invalid("Review the intercompany pair details."))?;
            validate_pair_input(&input)
                .map_err(|_| invalid("Review the intercompany pair details."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_pair(FinanceIntercompanyPairPrepareRequest {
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
                &FinanceIntercompanyCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact pair decide handler used by the Router and tests.
    pub async fn decide_pair(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        pair_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let action = match action {
                "confirm" => "confirm",
                "reverse" => "reverse",
                "reject" => "reject",
                _ => return Err(action_not_found()),
            };
            let input: IntercompanyDecisionInput = serde_json::from_value(value)
                .map_err(|_| invalid("Review the intercompany pair decision."))?;
            validate_pair_decision_input(&input)
                .map_err(|_| invalid("Review the intercompany pair decision."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide_pair(FinanceIntercompanyPairDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    pair_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceIntercompanyCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }
}

async fn group_entity_handler(
    State(state): State<Arc<FinanceIntercompanyCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.create_group_entity(&headers, &slug, request).await
}

async fn intercompany_create_handler(
    State(state): State<Arc<FinanceIntercompanyCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.create_intercompany(&headers, &slug, request).await
}

async fn intercompany_decide_handler(
    State(state): State<Arc<FinanceIntercompanyCommandHttpState>>,
    Path((slug, transaction_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_intercompany(&headers, &slug, &transaction_id, &action, request)
        .await
}

async fn pair_prepare_handler(
    State(state): State<Arc<FinanceIntercompanyCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare_pair(&headers, &slug, request).await
}

async fn pair_decide_handler(
    State(state): State<Arc<FinanceIntercompanyCommandHttpState>>,
    Path((slug, pair_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_pair(&headers, &slug, &pair_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_intercompany_command_http_router(
    targets: Vec<FinanceIntercompanyCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_intercompany_command_http_router_with_origin_policy(
        targets,
        FinanceAccountingProfilesOriginPolicy::Production,
    )
}

pub fn finance_intercompany_command_http_router_with_origin_policy(
    targets: Vec<FinanceIntercompanyCommandHttpTarget>,
    policy: FinanceAccountingProfilesOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceIntercompanyCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/group-entities",
            post(group_entity_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/intercompany",
            post(intercompany_create_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/intercompany/{transaction_id}/{action}",
            post(intercompany_decide_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/intercompany-pairs",
            post(pair_prepare_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/intercompany-pairs/{pair_id}/{action}",
            post(pair_decide_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "intercompany-command-1";
    const GROUP_ROUTE: &str = "/api/v1/holdings/acme/finance/group-entities";
    const CREATE_ROUTE: &str = "/api/v1/holdings/acme/finance/intercompany";
    const MATCH_ROUTE: &str = "/api/v1/holdings/acme/finance/intercompany/tx-1/match";
    const PAIR_ROUTE: &str = "/api/v1/holdings/acme/finance/intercompany-pairs";
    const CONFIRM_ROUTE: &str = "/api/v1/holdings/acme/finance/intercompany-pairs/pair-1/confirm";
    const VALID_GROUP: &[u8] =
        br#"{"companyId":"company-2","reportingName":"Sister Company","functionalCurrency":"THB"}"#;
    const VALID_CREATE: &[u8] = br#"{"targetCompanyId":"company-2","reference":"Loan 2026-01","currency":"THB","amount":"1250.50"}"#;
    const VALID_DECIDE: &[u8] = br#"{"expectedVersion":1,"reason":"Matched both sides."}"#;
    const VALID_PAIR: &[u8] = br#"{"reference":"Pair loan","source":{"companyId":"company-1","journalId":"journal-1","accountId":"account-1"},"target":{"companyId":"company-2","journalId":"journal-2","accountId":"account-2"},"currency":"THB","amount":"10.00","reason":"Reciprocal loan entries"}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
        error: Mutex<Option<(FailureKind, &'static str, &'static str)>>,
    }

    impl Fake {
        fn fail(&self) -> Option<BusinessError> {
            self.error
                .lock()
                .unwrap()
                .map(|(kind, code, message)| BusinessError::new(kind, code, message))
        }
    }

    impl FinanceIntercompanyCommandHttpBackend for Fake {
        fn create_group_entity<'a>(
            &'a self,
            request: FinanceGroupEntityCreateRequest<'a>,
        ) -> FinanceIntercompanyCommandHttpFuture<'a, GroupEntityCommandResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "group|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.input.company_id,
                    request.input.functional_currency,
                ));
                if let Some(error) = self.fail() {
                    return Err(error);
                }
                Ok(GroupEntityCommandResult {
                    id: format!("group-entity-{}", request.key.as_str()),
                    company_id: request.input.company_id.clone(),
                    status: "active".to_owned(),
                    version: 1,
                })
            })
        }

        fn create_intercompany<'a>(
            &'a self,
            request: FinanceIntercompanyCreateRequest<'a>,
        ) -> FinanceIntercompanyCommandHttpFuture<'a, IntercompanyCommandResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "create|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.input.target_company_id,
                    request.input.amount,
                ));
                if let Some(error) = self.fail() {
                    return Err(error);
                }
                Ok(IntercompanyCommandResult {
                    id: format!("intercompany-{}", request.key.as_str()),
                    status: "unmatched".to_owned(),
                    version: 1,
                    amount_minor: Some(125_050),
                })
            })
        }

        fn decide_intercompany<'a>(
            &'a self,
            request: FinanceIntercompanyDecideRequest<'a>,
        ) -> FinanceIntercompanyCommandHttpFuture<'a, IntercompanyCommandResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.transaction_id,
                    request.action,
                    request.input.expected_version,
                ));
                if let Some(error) = self.fail() {
                    return Err(error);
                }
                Ok(IntercompanyCommandResult {
                    id: request.transaction_id.to_owned(),
                    status: match request.action {
                        "match" => "matched",
                        "settle" => "settled",
                        _ => "eliminated",
                    }
                    .to_owned(),
                    version: request.input.expected_version + 1,
                    amount_minor: None,
                })
            })
        }

        fn prepare_pair<'a>(
            &'a self,
            request: FinanceIntercompanyPairPrepareRequest<'a>,
        ) -> FinanceIntercompanyCommandHttpFuture<'a, IntercompanyPairCommandResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "pair|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.input.source.company_id,
                    request.input.target.company_id,
                ));
                if let Some(error) = self.fail() {
                    return Err(error);
                }
                Ok(IntercompanyPairCommandResult {
                    id: format!("intercompany-pair-{}", request.key.as_str()),
                    status: "draft".to_owned(),
                    version: 1,
                })
            })
        }

        fn decide_pair<'a>(
            &'a self,
            request: FinanceIntercompanyPairDecideRequest<'a>,
        ) -> FinanceIntercompanyCommandHttpFuture<'a, IntercompanyPairCommandResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "pair-decide|{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.pair_id,
                    request.action,
                    request.input.expected_version,
                ));
                if let Some(error) = self.fail() {
                    return Err(error);
                }
                Ok(IntercompanyPairCommandResult {
                    id: request.pair_id.to_owned(),
                    status: match request.action {
                        "confirm" => "confirmed",
                        "reverse" => "reversed",
                        _ => "rejected",
                    }
                    .to_owned(),
                    version: request.input.expected_version + 1,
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
            finance_intercompany_command_http_router(vec![FinanceIntercompanyCommandHttpTarget {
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
    async fn command_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, head, body) = http_raw(
            addr,
            &request(
                GROUP_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_GROUP,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert!(head.contains("content-type: application/json"), "{head}");
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"group-entity-intercompany-command-1","companyId":"company-2","status":"active","version":1}}"#
        );

        let (status, head, body) = http_raw(
            addr,
            &request(
                CREATE_ROUTE,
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
            br#"{"data":{"id":"intercompany-intercompany-command-1","status":"unmatched","version":1,"amountMinor":125050}}"#
        );

        let (status, head, body) = http_raw(
            addr,
            &request(
                MATCH_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECIDE,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"tx-1","status":"matched","version":2}}"#
        );

        let (status, head, body) = http_raw(
            addr,
            &request(PAIR_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), VALID_PAIR),
        )
        .await;
        assert_eq!(status, 201);
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"intercompany-pair-intercompany-command-1","status":"draft","version":1}}"#
        );

        let (status, head, body) = http_raw(
            addr,
            &request(
                CONFIRM_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECIDE,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"pair-1","status":"confirmed","version":2}}"#
        );

        // Absent Origin is admitted (only a mismatched Origin fails).
        let (status, _head, _body) = http_raw(
            addr,
            &request(MATCH_ROUTE, Some(HOST), None, Some(KEY), VALID_DECIDE),
        )
        .await;
        assert_eq!(status, 200);

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "group|acme.example.com|acme|intercompany-command-1|company-2|THB",
                "create|acme.example.com|acme|intercompany-command-1|company-2|1250.50",
                "decide|acme.example.com|acme|intercompany-command-1|tx-1|match|1",
                "pair|acme.example.com|acme|intercompany-command-1|company-1|company-2",
                "pair-decide|acme.example.com|acme|intercompany-command-1|pair-1|confirm|1",
                "decide|acme.example.com|acme|intercompany-command-1|tx-1|match|1",
            ]
        );
    }

    #[tokio::test]
    async fn command_router_transport_errors_pin_bytes_codes_and_order() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let not_found = exact_error("NOT_FOUND", "Not found.");
        let action_not_found = exact_error("NOT_FOUND", "Finance resource not found.");
        let origin_forbidden = exact_error("ORIGIN_FORBIDDEN", "Use the application origin.");
        let key_required = exact_error("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.");
        let invalid_json = exact_error("INVALID_JSON", "Request body must be valid JSON.");
        let invalid_group = exact_error("VALIDATION_FAILED", "Group entity details are invalid.");
        let invalid_create = exact_error("VALIDATION_FAILED", "Invalid intercompany transaction.");
        let invalid_decide = exact_error(
            "VALIDATION_FAILED",
            "Intercompany decision evidence is required.",
        );
        let invalid_pair =
            exact_error("VALIDATION_FAILED", "Review the intercompany pair details.");
        let invalid_pair_decide = exact_error(
            "VALIDATION_FAILED",
            "Review the intercompany pair decision.",
        );
        let oversize = exact_error("BODY_TOO_LARGE", "Use a smaller intercompany request.");

        let cases: Vec<(Vec<u8>, u16, String)> = vec![
            (
                request(
                    "/api/v1/holdings/other/finance/group-entities",
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_GROUP,
                ),
                404,
                not_found.clone(),
            ),
            (
                request(
                    GROUP_ROUTE,
                    Some(HOST),
                    Some("https://evil.example"),
                    Some(KEY),
                    VALID_GROUP,
                ),
                403,
                origin_forbidden,
            ),
            (
                request(GROUP_ROUTE, Some(HOST), Some(ORIGIN), None, VALID_GROUP),
                422,
                key_required,
            ),
            (
                request(
                    GROUP_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some("k1"),
                    VALID_GROUP,
                ),
                422,
                exact_error(
                    "COMMAND_KEY_REQUIRED",
                    "Use a valid Idempotency-Key for this action.",
                ),
            ),
            // Retained order: schema validation precedes the key gate.
            (
                request(
                    GROUP_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    None,
                    br#"{"companyId":""}"#,
                ),
                422,
                invalid_group.clone(),
            ),
            (
                request(
                    CREATE_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"amount":"1,000.00"}"#,
                ),
                422,
                invalid_create,
            ),
            (
                request(
                    PAIR_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"reference":"x"}"#,
                ),
                422,
                invalid_pair,
            ),
            (
                request(
                    GROUP_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    b"not-json",
                ),
                422,
                invalid_json.clone(),
            ),
            (
                request(
                    "/api/v1/holdings/acme/finance/intercompany/tx-1/post",
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_DECIDE,
                ),
                404,
                action_not_found.clone(),
            ),
            (
                request(
                    "/api/v1/holdings/acme/finance/intercompany-pairs/pair-1/post",
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_DECIDE,
                ),
                404,
                action_not_found,
            ),
            (
                request(
                    MATCH_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"expectedVersion":0,"reason":"short"}"#,
                ),
                422,
                invalid_decide,
            ),
            (
                request(
                    CONFIRM_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    br#"{"expectedVersion":0,"reason":"short"}"#,
                ),
                422,
                invalid_pair_decide,
            ),
            (
                request(
                    CREATE_ROUTE,
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    &vec![b' '; BODY_LIMIT + 1],
                ),
                413,
                oversize,
            ),
        ];
        for (raw, expected_status, expected_body) in cases {
            let (status, _head, body) = http_raw(addr, &raw).await;
            assert_eq!(
                status,
                expected_status,
                "body: {}",
                String::from_utf8_lossy(&body)
            );
            assert_eq!(body, expected_body.as_bytes());
        }
        let _ = invalid_json;
        let _ = invalid_group;

        // Backend business errors pass through with their kind mapping.
        *fake.error.lock().unwrap() = Some((
            FailureKind::Conflict,
            "INTERCOMPANY_CHANGED",
            "The intercompany item is no longer unmatched; reload before deciding.",
        ));
        let (status, _head, body) = http_raw(
            addr,
            &request(
                MATCH_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECIDE,
            ),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(
            body,
            exact_error(
                "INTERCOMPANY_CHANGED",
                "The intercompany item is no longer unmatched; reload before deciding.",
            )
            .as_bytes()
        );
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        struct Backend;
        impl FinanceIntercompanyCommandHttpBackend for Backend {
            fn create_group_entity<'a>(
                &'a self,
                _request: FinanceGroupEntityCreateRequest<'a>,
            ) -> FinanceIntercompanyCommandHttpFuture<'a, GroupEntityCommandResult> {
                Box::pin(async { Err(missing()) })
            }
            fn create_intercompany<'a>(
                &'a self,
                _request: FinanceIntercompanyCreateRequest<'a>,
            ) -> FinanceIntercompanyCommandHttpFuture<'a, IntercompanyCommandResult> {
                Box::pin(async { Err(missing()) })
            }
            fn decide_intercompany<'a>(
                &'a self,
                _request: FinanceIntercompanyDecideRequest<'a>,
            ) -> FinanceIntercompanyCommandHttpFuture<'a, IntercompanyCommandResult> {
                Box::pin(async { Err(missing()) })
            }
            fn prepare_pair<'a>(
                &'a self,
                _request: FinanceIntercompanyPairPrepareRequest<'a>,
            ) -> FinanceIntercompanyCommandHttpFuture<'a, IntercompanyPairCommandResult>
            {
                Box::pin(async { Err(missing()) })
            }
            fn decide_pair<'a>(
                &'a self,
                _request: FinanceIntercompanyPairDecideRequest<'a>,
            ) -> FinanceIntercompanyCommandHttpFuture<'a, IntercompanyPairCommandResult>
            {
                Box::pin(async { Err(missing()) })
            }
        }
        let target = |host: &str, origin: &str| FinanceIntercompanyCommandHttpTarget {
            host: host.to_owned(),
            holding_slug: "acme".to_owned(),
            origin: origin.to_owned(),
            backend: Arc::new(Backend),
        };
        assert!(
            finance_intercompany_command_http_router(vec![
                target(HOST, ORIGIN),
                target(HOST, ORIGIN)
            ])
            .is_err()
        );
        assert!(
            finance_intercompany_command_http_router(vec![target(
                HOST,
                "https://other.example.com"
            )])
            .is_err()
        );
        assert!(finance_intercompany_command_http_router(vec![target(HOST, ORIGIN)]).is_ok());
    }
}
