//! Owner-local HTTP ingress for the native Finance Thai
//! withholding commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/payments/{id}/withholding-assessments` (201),
//! `POST finance/withholding-assessments/{id}/decide` (200),
//! `POST finance/withholding-months` (201),
//! `POST finance/withholding-months/{id}/decide` (200),
//! `POST finance/withholding-months/{id}/remit` (200) and
//! `POST finance/withholding-remittances/{id}/reverse` (200).
//! Transport facts only, in retained handler order: registered
//! Host/Holding target, exact origin, bounded JSON body,
//! schema-valid input, then the `Idempotency-Key` gate
//! (`needCommand`). The Account session, tax permissions, the
//! `finance.tax` purchase decisions, cross-owner ports and the
//! serializable owner unit (including
//! `lock_finance_withholding_command_sources` and the command
//! services in `finance_withholding_command`) remain
//! composition responsibilities supplied through the backend
//! trait.
use super::finance_withholding_command::{
    WithholdingDecisionInput, WithholdingDecisionResult, WithholdingPackageDecisionInput,
    WithholdingPackageDecisionResult, WithholdingPackageInput, WithholdingPackageResult,
    WithholdingPrepareInput, WithholdingPrepareResult, WithholdingRemitInput,
    WithholdingRemitResult, WithholdingReverseInput, WithholdingReverseResult,
    validate_withholding_decision, validate_withholding_package,
    validate_withholding_package_decision, validate_withholding_prepare,
    validate_withholding_remit, validate_withholding_reverse,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;

pub type FinanceWithholdingCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceWithholdingCommandResponse<T> {
    pub data: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinanceWithholdingCommandOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

macro_rules! request_struct {
    ($name:ident, $input:ty, $(pub $field:ident: &'a str),* $(,)?) => {
        pub struct $name<'a> {
            pub host: &'a str,
            pub holding_slug: &'a str,
            pub headers: &'a HeaderMap,
            pub key: &'a CommandKey,
            $(pub $field: &'a str,)*
            pub input: $input,
        }
    };
}

request_struct!(
    FinanceWithholdingPrepareRequest,
    WithholdingPrepareInput,
    pub payment_id: &'a str
);
request_struct!(
    FinanceWithholdingDecideRequest,
    WithholdingDecisionInput,
    pub assessment_id: &'a str
);
request_struct!(FinanceWithholdingPackageRequest, WithholdingPackageInput,);
request_struct!(
    FinanceWithholdingPackageDecideRequest,
    WithholdingPackageDecisionInput,
    pub package_id: &'a str
);
request_struct!(
    FinanceWithholdingRemitRequest,
    WithholdingRemitInput,
    pub package_id: &'a str
);
request_struct!(
    FinanceWithholdingReverseRequest,
    WithholdingReverseInput,
    pub remittance_id: &'a str
);

/// Composition-owned session, authority, ports and owner-unit adapter.
pub trait FinanceWithholdingCommandHttpBackend: Send + Sync {
    fn prepare_assessment<'a>(
        &'a self,
        request: FinanceWithholdingPrepareRequest<'a>,
    ) -> FinanceWithholdingCommandHttpFuture<'a, WithholdingPrepareResult>;
    fn decide_assessment<'a>(
        &'a self,
        request: FinanceWithholdingDecideRequest<'a>,
    ) -> FinanceWithholdingCommandHttpFuture<'a, WithholdingDecisionResult>;
    fn prepare_package<'a>(
        &'a self,
        request: FinanceWithholdingPackageRequest<'a>,
    ) -> FinanceWithholdingCommandHttpFuture<'a, WithholdingPackageResult>;
    fn decide_package<'a>(
        &'a self,
        request: FinanceWithholdingPackageDecideRequest<'a>,
    ) -> FinanceWithholdingCommandHttpFuture<'a, WithholdingPackageDecisionResult>;
    fn remit_package<'a>(
        &'a self,
        request: FinanceWithholdingRemitRequest<'a>,
    ) -> FinanceWithholdingCommandHttpFuture<'a, WithholdingRemitResult>;
    fn reverse_remittance<'a>(
        &'a self,
        request: FinanceWithholdingReverseRequest<'a>,
    ) -> FinanceWithholdingCommandHttpFuture<'a, WithholdingReverseResult>;
}

pub struct FinanceWithholdingCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FinanceWithholdingCommandHttpBackend>,
}

pub struct FinanceWithholdingCommandHttpState {
    targets: BTreeMap<(String, String), FinanceWithholdingCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceWithholdingCommandHttpTarget,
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

fn valid_origin(origin: &str, host: &str, policy: FinanceWithholdingCommandOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceWithholdingCommandOriginPolicy::NonProduction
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
    body: &FinanceWithholdingCommandResponse<T>,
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

impl FinanceWithholdingCommandHttpState {
    pub fn new(targets: Vec<FinanceWithholdingCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceWithholdingCommandOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceWithholdingCommandHttpTarget>,
        policy: FinanceWithholdingCommandOriginPolicy,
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
                    "FINANCE_WITHHOLDING_COMMAND_HTTP_CONFIGURATION_INVALID",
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
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller withholding request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    pub async fn prepare_assessment(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        payment_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: WithholdingPrepareInput = serde_json::from_value(value)
                .map_err(|_| invalid("Invalid withholding assessment."))?;
            validate_withholding_prepare(&input)
                .map_err(|_| invalid("Invalid withholding assessment."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_assessment(FinanceWithholdingPrepareRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    payment_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceWithholdingCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    pub async fn decide_assessment(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        assessment_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            if action != "decide" {
                return Err(action_not_found());
            }
            let input: WithholdingDecisionInput = serde_json::from_value(value)
                .map_err(|_| invalid("Invalid withholding decision."))?;
            validate_withholding_decision(&input)
                .map_err(|_| invalid("Invalid withholding decision."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide_assessment(FinanceWithholdingDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    assessment_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceWithholdingCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }

    pub async fn prepare_package(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: WithholdingPackageInput = serde_json::from_value(value)
                .map_err(|_| invalid("Invalid withholding package."))?;
            validate_withholding_package(&input)
                .map_err(|_| invalid("Invalid withholding package."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_package(FinanceWithholdingPackageRequest {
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
                &FinanceWithholdingCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    pub async fn decide_package(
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
            if action != "decide" {
                return Err(action_not_found());
            }
            let input: WithholdingPackageDecisionInput = serde_json::from_value(value)
                .map_err(|_| invalid("Invalid withholding package decision."))?;
            validate_withholding_package_decision(&input)
                .map_err(|_| invalid("Invalid withholding package decision."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide_package(FinanceWithholdingPackageDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    package_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceWithholdingCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }

    pub async fn remit_package(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        package_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: WithholdingRemitInput = serde_json::from_value(value)
                .map_err(|_| invalid("Invalid withholding remittance."))?;
            validate_withholding_remit(&input)
                .map_err(|_| invalid("Invalid withholding remittance."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .remit_package(FinanceWithholdingRemitRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    package_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceWithholdingCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }

    pub async fn reverse_remittance(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        remittance_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: WithholdingReverseInput = serde_json::from_value(value)
                .map_err(|_| invalid("Invalid withholding remittance reversal."))?;
            validate_withholding_reverse(&input)
                .map_err(|_| invalid("Invalid withholding remittance reversal."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .reverse_remittance(FinanceWithholdingReverseRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    remittance_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceWithholdingCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }
}

async fn prepare_handler(
    State(state): State<Arc<FinanceWithholdingCommandHttpState>>,
    Path((slug, payment_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .prepare_assessment(&headers, &slug, &payment_id, request)
        .await
}

async fn decide_handler(
    State(state): State<Arc<FinanceWithholdingCommandHttpState>>,
    Path((slug, assessment_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_assessment(&headers, &slug, &assessment_id, &action, request)
        .await
}

async fn package_handler(
    State(state): State<Arc<FinanceWithholdingCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare_package(&headers, &slug, request).await
}

async fn package_decide_handler(
    State(state): State<Arc<FinanceWithholdingCommandHttpState>>,
    Path((slug, package_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide_package(&headers, &slug, &package_id, &action, request)
        .await
}

async fn remit_handler(
    State(state): State<Arc<FinanceWithholdingCommandHttpState>>,
    Path((slug, package_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .remit_package(&headers, &slug, &package_id, request)
        .await
}

async fn reverse_handler(
    State(state): State<Arc<FinanceWithholdingCommandHttpState>>,
    Path((slug, remittance_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .reverse_remittance(&headers, &slug, &remittance_id, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_withholding_command_http_router(
    targets: Vec<FinanceWithholdingCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_withholding_command_http_router_with_origin_policy(
        targets,
        FinanceWithholdingCommandOriginPolicy::Production,
    )
}

pub fn finance_withholding_command_http_router_with_origin_policy(
    targets: Vec<FinanceWithholdingCommandHttpTarget>,
    policy: FinanceWithholdingCommandOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceWithholdingCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/payments/{payment_id}/withholding-assessments",
            post(prepare_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/withholding-assessments/{assessment_id}/{action}",
            post(decide_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/withholding-months",
            post(package_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/withholding-months/{package_id}/{action}",
            post(package_decide_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/withholding-months/{package_id}/remit",
            post(remit_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/withholding-remittances/{remittance_id}/reverse",
            post(reverse_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "withholding-command-1";
    const VALID_PREPARE: &[u8] = br#"{"expectedVersion":1,"payerIdentityId":"payer-1","payeeIdentityId":"payee-1","liabilityAccountId":"liability-1","rulePackVersion":"TH-WHT-2026-10-03-r1","classificationEvidence":"Reviewed contract CT-1 for services.","allocations":[{"invoiceId":"inv-1","amount":"1070.00"}],"lines":[{"invoiceId":"inv-1","sourceLineId":"line-1","category":"service","contractRef":"CT-1","contractTotal":"1000.00"}]}"#;
    const VALID_DECISION: &[u8] =
        br#"{"expectedVersion":1,"action":"approve","reason":"Verified the classified withholding source."}"#;
    const VALID_PACKAGE: &[u8] =
        br#"{"month":"2026-09","formKind":"PND53","reason":"Monthly supplier withholding workpaper."}"#;
    const VALID_REMIT: &[u8] = br#"{"expectedVersion":2,"bankAccountId":"bank-1","bankTransactionId":"txn-1","bankVersion":1,"bankReference":"REF-1","filingChannel":"manual","filingEvidence":"Revenue department receipt RD-1."}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceWithholdingCommandHttpBackend for Fake {
        fn prepare_assessment<'a>(
            &'a self,
            request: FinanceWithholdingPrepareRequest<'a>,
        ) -> FinanceWithholdingCommandHttpFuture<'a, WithholdingPrepareResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("prepare|{}", request.payment_id));
                Ok(WithholdingPrepareResult {
                    id: format!("withholding-{}", request.key.as_str()),
                    status: "draft".to_owned(),
                    version: 1,
                    income_minor: 100000,
                    tax_minor: 3000,
                    net_bank_minor: 104000,
                })
            })
        }

        fn decide_assessment<'a>(
            &'a self,
            request: FinanceWithholdingDecideRequest<'a>,
        ) -> FinanceWithholdingCommandHttpFuture<'a, WithholdingDecisionResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("decide|{}", request.assessment_id));
                Ok(WithholdingDecisionResult {
                    id: request.assessment_id.to_owned(),
                    status: "approved".to_owned(),
                    version: request.input.expected_version + 1,
                })
            })
        }

        fn prepare_package<'a>(
            &'a self,
            request: FinanceWithholdingPackageRequest<'a>,
        ) -> FinanceWithholdingCommandHttpFuture<'a, WithholdingPackageResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("package|{}", request.input.month));
                Ok(WithholdingPackageResult {
                    id: format!("withholding-month-{}", request.key.as_str()),
                    status: "draft".to_owned(),
                    version: 1,
                    tax_minor: 3000,
                    monthly_tax_minor: 3000,
                    edition: 1,
                })
            })
        }

        fn decide_package<'a>(
            &'a self,
            request: FinanceWithholdingPackageDecideRequest<'a>,
        ) -> FinanceWithholdingCommandHttpFuture<'a, WithholdingPackageDecisionResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("package-decide|{}", request.package_id));
                Ok(WithholdingPackageDecisionResult {
                    id: request.package_id.to_owned(),
                    status: "approved".to_owned(),
                    version: request.input.expected_version + 1,
                })
            })
        }

        fn remit_package<'a>(
            &'a self,
            request: FinanceWithholdingRemitRequest<'a>,
        ) -> FinanceWithholdingCommandHttpFuture<'a, WithholdingRemitResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("remit|{}", request.package_id));
                Ok(WithholdingRemitResult {
                    id: request.package_id.to_owned(),
                    status: "settled".to_owned(),
                    version: request.input.expected_version + 1,
                    remittance_id: format!("withholding-remit-{}", request.key.as_str()),
                    journal_id: "journal-1".to_owned(),
                    amount_minor: 3000,
                })
            })
        }

        fn reverse_remittance<'a>(
            &'a self,
            request: FinanceWithholdingReverseRequest<'a>,
        ) -> FinanceWithholdingCommandHttpFuture<'a, WithholdingReverseResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("reverse|{}", request.remittance_id));
                Ok(WithholdingReverseResult {
                    id: request.remittance_id.to_owned(),
                    status: "reversed".to_owned(),
                    version: request.input.expected_version + 1,
                    journal_id: "journal-2".to_owned(),
                    package_id: "withholding-month-1".to_owned(),
                })
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router =
            finance_withholding_command_http_router(vec![FinanceWithholdingCommandHttpTarget {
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
    async fn withholding_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/payments/pay-1/withholding-assessments",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_PREPARE,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert_eq!(
            body,
            br#"{"data":{"id":"withholding-withholding-command-1","status":"draft","version":1,"incomeMinor":100000,"taxMinor":3000,"netBankMinor":104000}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/withholding-assessments/assess-1/decide",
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
            br#"{"data":{"id":"assess-1","status":"approved","version":2}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/withholding-months",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_PACKAGE,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(
            body,
            br#"{"data":{"id":"withholding-month-withholding-command-1","status":"draft","version":1,"taxMinor":3000,"monthlyTaxMinor":3000,"edition":1}}"#
        );

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/withholding-months/month-1/remit",
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_REMIT,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"month-1","status":"settled","version":3,"remittanceId":"withholding-remit-withholding-command-1","journalId":"journal-1","amountMinor":3000}}"#
        );

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "prepare|pay-1",
                "decide|assess-1",
                "package|2026-09",
                "remit|month-1"
            ]
        );
    }

    #[tokio::test]
    async fn withholding_router_rejects_unknown_action_and_missing_key() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, _head, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/withholding-assessments/assess-1/publish",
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
                "/api/v1/holdings/acme/finance/withholding-months",
                Some(HOST),
                Some(ORIGIN),
                None,
                VALID_PACKAGE,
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
        let target = || FinanceWithholdingCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(Fake::default()),
        };
        assert!(finance_withholding_command_http_router(vec![target(), target()]).is_err());
    }
}
