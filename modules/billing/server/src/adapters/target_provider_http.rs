//! Owner-local HTTP ingress for native target provider evidence commands.
//!
//! Transport facts only: registered Host/Holding target, exact origin,
//! Idempotency-Key, bounded exact JSON input and business-error mapping. The
//! Account/Platform session, current Holding authority and serializable
//! Control unit remain composition responsibilities supplied through the
//! backend trait.
use crate::domain::target_provider_command::{
    BillingTargetProviderCommand, VerifyProviderCost, VerifyStatement,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type BillingTargetProviderHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BillingTargetProviderHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: BillingTargetProviderCommand,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct BillingTargetProviderHttpResponse {
    /// Exact `{ok:true}` command receipt.
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

/// Composition owns the session, authority and serializable Control unit.
pub trait BillingTargetProviderHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: BillingTargetProviderHttpRequest<'a>,
    ) -> BillingTargetProviderHttpFuture<'a, BillingTargetProviderHttpResponse>;
}

pub struct BillingTargetProviderHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn BillingTargetProviderHttpBackend>,
}

pub struct BillingTargetProviderHttpState {
    targets: BTreeMap<(String, String, String), BillingTargetProviderHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingTargetProviderHttpTarget,
    host: &'a str,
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

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Use a valid provider evidence request.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_TARGET_PROVIDER_SOURCE_INVALID",
        "The native provider evidence response is unavailable.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    }) || origin
        .strip_prefix("http://127.0.0.1:")
        .is_some_and(|port| {
            !port.is_empty() && port.chars().count() <= 5 && port.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn secured(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn json_response(status: StatusCode, value: Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    secured(response)
}

fn error_response(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    json_response(
        status,
        json!({"error": {"code": error.code, "message": error.message}}),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProviderCostBody {
    version: i64,
    reason: String,
    target_month: String,
    source_key: String,
    provider: String,
    statement_id: String,
    original_currency: String,
    original_minor: i64,
    fx_numerator: i64,
    fx_denominator: i64,
    provider_cost_satang: i64,
    evidence_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StatementBody {
    version: i64,
    reason: String,
    target_month: String,
    provider: String,
    statement_id: String,
    original_currency: String,
    provider_total_minor: i64,
    evidence_id: String,
}

impl BillingTargetProviderHttpState {
    pub fn new(targets: Vec<BillingTargetProviderHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.company_id.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || configured
                    .insert(
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.company_id.clone(),
                        ),
                        target,
                    )
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "BILLING_TARGET_PROVIDER_HTTP_CONFIGURATION_INVALID",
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
        let host = unique_header(headers, "host")?.ok_or_else(missing)?;
        let requested = unique_header(headers, "x-erpx-context-company")?;
        let selected = requested.and_then(|company| {
            self.targets.get(&(
                host.to_owned(),
                holding_slug.to_owned(),
                company.to_owned(),
            ))
        });
        let target = match selected {
            Some(target) => target,
            None => {
                let mut candidates = self
                    .targets
                    .iter()
                    .filter(|((h, s, _), _)| h == host && s == holding_slug);
                let (_, target) = candidates.next().ok_or_else(missing)?;
                if candidates.next().is_some() {
                    return Err(if requested.is_some() {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_CONTEXT_CHANGED",
                            "Your work role changed. Reload and review before submitting.",
                        )
                    } else {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_COMPANY_REQUIRED",
                            "Select the Company before reading this Holding workspace.",
                        )
                    });
                }
                target
            }
        };
        if unique_header(headers, "origin")?.is_none_or(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    fn command_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(command_key_required)?;
        if !(8..=180).contains(&key.chars().count())
            || !key.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-')
            })
        {
            return Err(command_key_required());
        }
        CommandKey::new(key)
    }

    fn content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
        let content_type = unique_header(headers, "content-type")?
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(request_invalid());
        }
        Ok(())
    }

    async fn execute(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
        build: impl FnOnce(&[u8], CommandKey) -> Result<BillingTargetProviderCommand, BusinessError>,
    ) -> Response {
        let result: Result<Response, BusinessError> = async {
            if query.is_some() {
                return Err(request_invalid());
            }
            let target = self.target(headers, holding_slug)?;
            Self::content_type(headers)?;
            let key = Self::command_key(headers)?;
            if body.len() > BODY_LIMIT {
                return Err(request_invalid());
            }
            let command = build(body, key)?;
            command.validate()?;
            let response = target
                .target
                .backend
                .execute(BillingTargetProviderHttpRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    command,
                    headers,
                })
                .await?;
            if response.data != json!({"ok": true}) {
                return Err(source_invalid());
            }
            Ok(json_response(
                StatusCode::OK,
                json!({"data": {"ok": true}, "context": response.context}),
            ))
        }
        .await;
        result.unwrap_or_else(error_response)
    }
}

fn build_provider_cost(
    body: &[u8],
    key: CommandKey,
) -> Result<BillingTargetProviderCommand, BusinessError> {
    let parsed = serde_json::from_slice::<ProviderCostBody>(body).map_err(|_| request_invalid())?;
    Ok(BillingTargetProviderCommand::ProviderCost(
        VerifyProviderCost {
            key,
            expected_version: parsed.version,
            reason: parsed.reason,
            target_month: parsed.target_month,
            source_key: parsed.source_key,
            provider: parsed.provider,
            statement_id: parsed.statement_id,
            original_currency: parsed.original_currency,
            original_minor: parsed.original_minor,
            fx_numerator: parsed.fx_numerator,
            fx_denominator: parsed.fx_denominator,
            provider_cost_satang: parsed.provider_cost_satang,
            evidence_id: RecordId::new(parsed.evidence_id).map_err(|_| request_invalid())?,
        },
    ))
}

fn build_statement(
    body: &[u8],
    key: CommandKey,
) -> Result<BillingTargetProviderCommand, BusinessError> {
    let parsed = serde_json::from_slice::<StatementBody>(body).map_err(|_| request_invalid())?;
    Ok(BillingTargetProviderCommand::Statement(VerifyStatement {
        key,
        expected_version: parsed.version,
        reason: parsed.reason,
        target_month: parsed.target_month,
        provider: parsed.provider,
        statement_id: parsed.statement_id,
        original_currency: parsed.original_currency,
        provider_total_minor: parsed.provider_total_minor,
        evidence_id: RecordId::new(parsed.evidence_id).map_err(|_| request_invalid())?,
    }))
}

async fn cost_handler(
    State(state): State<Arc<BillingTargetProviderHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .execute(
            &headers,
            &holding_slug,
            query.as_deref(),
            &body,
            build_provider_cost,
        )
        .await
}

async fn statement_handler(
    State(state): State<Arc<BillingTargetProviderHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .execute(
            &headers,
            &holding_slug,
            query.as_deref(),
            &body,
            build_statement,
        )
        .await
}

pub fn billing_target_provider_router(
    targets: Vec<BillingTargetProviderHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingTargetProviderHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/target/provider/cost",
            post(cost_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/target/provider/statement",
            post(statement_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
        data: Value,
        error: Option<BusinessError>,
    }

    impl Fake {
        fn ok() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                data: json!({"ok": true}),
                error: None,
            }
        }
    }

    impl BillingTargetProviderHttpBackend for Fake {
        fn execute<'a>(
            &'a self,
            request: BillingTargetProviderHttpRequest<'a>,
        ) -> BillingTargetProviderHttpFuture<'a, BillingTargetProviderHttpResponse> {
            Box::pin(async move {
                let detail = match &request.command {
                    BillingTargetProviderCommand::ProviderCost(command) => format!(
                        "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
                        command.target_month,
                        command.source_key,
                        command.provider,
                        command.statement_id,
                        command.original_currency,
                        command.original_minor,
                        command.fx_numerator,
                        command.fx_denominator,
                        command.provider_cost_satang,
                        command.evidence_id.as_str(),
                    ),
                    BillingTargetProviderCommand::Statement(command) => format!(
                        "{}:{}:{}:{}:{}:{}",
                        command.target_month,
                        command.provider,
                        command.statement_id,
                        command.original_currency,
                        command.provider_total_minor,
                        command.evidence_id.as_str(),
                    ),
                };
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request.command.action(),
                    request.command.expected_version(),
                    request.command.key().as_str(),
                    detail
                ));
                if let Some(error) = self.error.clone() {
                    return Err(error);
                }
                Ok(BillingTargetProviderHttpResponse {
                    data: self.data.clone(),
                    context: json!({"companyId": "acme-co"}),
                })
            })
        }
    }

    fn target(backend: Arc<Fake>) -> BillingTargetProviderHttpTarget {
        BillingTargetProviderHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: ORIGIN.into(),
            backend,
        }
    }

    #[test]
    fn routes_by_context_company_and_rejects_closed() {
        fn company_headers(company: Option<&str>) -> HeaderMap {
            let mut headers = headers(Some(ORIGIN), None);
            if let Some(company) = company {
                headers.insert("x-erpx-context-company", company.parse().unwrap());
            }
            headers
        }
        let mut beta = target(Arc::new(Fake::ok()));
        beta.company_id = "beacon-co".into();
        let state = BillingTargetProviderHttpState::new(vec![
            target(Arc::new(Fake::ok())),
            beta,
        ])
        .unwrap();
        let beacon_headers = company_headers(Some("beacon-co"));
        let parsed = state.target(&beacon_headers, "acme").unwrap();
        assert_eq!(parsed.target.company_id, "beacon-co");
        let acme_headers = company_headers(Some("acme-co"));
        let parsed = state.target(&acme_headers, "acme").unwrap();
        assert_eq!(parsed.target.company_id, "acme-co");
        let error = state
            .target(&company_headers(Some("other-co")), "acme")
            .err()
            .unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let error = state.target(&company_headers(None), "acme").err().unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_COMPANY_REQUIRED");
    }

    fn state_with(fake: Arc<Fake>) -> BillingTargetProviderHttpState {
        BillingTargetProviderHttpState::new(vec![target(fake)]).unwrap()
    }

    fn state() -> (BillingTargetProviderHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake::ok());
        (state_with(fake.clone()), fake)
    }

    fn headers(origin: Option<&str>, key: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        if let Some(origin) = origin {
            headers.insert("origin", origin.parse().unwrap());
        }
        if let Some(key) = key {
            headers.insert("idempotency-key", key.parse().unwrap());
        }
        headers.insert("content-type", "application/json".parse().unwrap());
        headers
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    const HOST: &str = "holding.erpxbrowser.test:3102";
    const ORIGIN: &str = "http://127.0.0.1:3102";
    const KEY: &str = "billing:provider:1";

    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const ORIGIN_FORBIDDEN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use the application origin.");
    const COMMAND_KEY_REQUIRED: (&str, &str) = (
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    );
    const REQUEST_INVALID: (&str, &str) = (
        "VALIDATION_FAILED",
        "Use a valid provider evidence request.",
    );
    const DOMAIN_INVALID: (&str, &str) = (
        "BILLING_REQUEST_INVALID",
        "Use one bounded Billing request.",
    );
    const SOURCE_INVALID: (&str, &str) = (
        "BILLING_TARGET_PROVIDER_SOURCE_INVALID",
        "The native provider evidence response is unavailable.",
    );
    const CONFIGURATION_INVALID: (&str, &str) = (
        "BILLING_TARGET_PROVIDER_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    );

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    fn assert_secured(response: &Response) {
        assert_eq!(response.headers()["content-type"], "application/json");
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(response.headers()["referrer-policy"], "no-referrer");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    }

    fn body_of(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = block_on(to_bytes(response.into_body(), 64 * 1024)).unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn assert_error(response: Response, status: StatusCode, error: (&str, &str)) {
        assert_secured(&response);
        let (actual, body) = body_of(response);
        assert_eq!(actual, status);
        assert_eq!(body, exact_error(error.0, error.1));
    }

    fn with_error(error: BusinessError) -> Arc<Fake> {
        Arc::new(Fake {
            error: Some(error),
            ..Fake::ok()
        })
    }

    const OK_BODY: &str = r#"{"context":{"companyId":"acme-co"},"data":{"ok":true}}"#;
    const COST: &[u8] = br#"{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"evidence-1"}"#;
    const STATEMENT: &[u8] = br#"{"version":2,"reason":"Reviewed provider statement","targetMonth":"2026-12","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","providerTotalMinor":1000,"evidenceId":"evidence-1"}"#;

    #[test]
    fn forwards_exact_cost_and_statement_commands() {
        let (state, fake) = state();
        for (body, build) in [
            (COST, build_provider_cost as fn(&[u8], CommandKey) -> _),
            (STATEMENT, build_statement),
        ] {
            let response = block_on(state.execute(
                &headers(Some(ORIGIN), Some(KEY)),
                "acme",
                None,
                body,
                build,
            ));
            assert_secured(&response);
            let (status, text) = body_of(response);
            assert_eq!(status, StatusCode::OK);
            assert_eq!(text, OK_BODY);
        }
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                format!(
                    "{HOST}:acme:verify-provider-cost:2:{KEY}:2026-12:{}:openai:stmt-1:USD:1000:36:1:36000:evidence-1",
                    "a".repeat(64)
                ),
                format!("{HOST}:acme:verify-statement:2:{KEY}:2026-12:openai:stmt-1:USD:1000:evidence-1"),
            ]
        );
    }

    #[test]
    fn rejects_without_origin() {
        let (state, fake) = state();
        assert_error(
            block_on(state.execute(
                &headers(None, Some(KEY)),
                "acme",
                None,
                COST,
                build_provider_cost,
            )),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn rejects_wrong_origin_unknown_holding_and_missing_host() {
        let (state, _) = state();
        assert_error(
            block_on(state.execute(
                &headers(Some("https://evil.test"), Some(KEY)),
                "acme",
                None,
                COST,
                build_provider_cost,
            )),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        assert_error(
            block_on(state.execute(
                &headers(Some(ORIGIN), Some(KEY)),
                "other",
                None,
                COST,
                build_provider_cost,
            )),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        let mut no_host = headers(Some(ORIGIN), Some(KEY));
        no_host.remove("host");
        assert_error(
            block_on(state.execute(&no_host, "acme", None, COST, build_provider_cost)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
    }

    #[test]
    fn rejects_missing_bad_and_duplicate_keys() {
        let (state, _) = state();
        for key in [None, Some("short"), Some("billing provider 1"), Some("")] {
            assert_error(
                block_on(state.execute(
                    &headers(Some(ORIGIN), key),
                    "acme",
                    None,
                    COST,
                    build_provider_cost,
                )),
                StatusCode::UNPROCESSABLE_ENTITY,
                COMMAND_KEY_REQUIRED,
            );
        }
        let mut duplicate = headers(Some(ORIGIN), Some(KEY));
        duplicate.append("idempotency-key", KEY.parse().unwrap());
        assert_error(
            block_on(state.execute(
                &duplicate,
                "acme",
                None,
                COST,
                build_provider_cost,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
    }

    #[test]
    fn rejects_bad_content_type_and_query() {
        let (state, _) = state();
        let mut wrong_type = headers(Some(ORIGIN), Some(KEY));
        wrong_type.insert("content-type", "text/plain".parse().unwrap());
        assert_error(
            block_on(state.execute(
                &wrong_type,
                "acme",
                None,
                COST,
                build_provider_cost,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        let mut missing_type = headers(Some(ORIGIN), Some(KEY));
        missing_type.remove("content-type");
        assert_error(
            block_on(state.execute(
                &missing_type,
                "acme",
                None,
                COST,
                build_provider_cost,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.execute(
                &headers(Some(ORIGIN), Some(KEY)),
                "acme",
                Some("debug=1"),
                COST,
                build_provider_cost,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        let mut charset = headers(Some(ORIGIN), Some(KEY));
        charset.insert(
            "content-type",
            "application/json; charset=utf-8".parse().unwrap(),
        );
        let response = block_on(state.execute(
            &charset,
            "acme",
            None,
            COST,
            build_provider_cost,
        ));
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[test]
    fn rejects_malformed_missing_unknown_and_cross_bodies() {
        let (state, _) = state();
        for body in [
            br#"{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"evidence-1"}"#.as_slice(),
            br#"{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"evidence-1"#.as_slice(),
            br#"{"version":"2","reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"evidence-1"}"#.as_slice(),
            br#"{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"evidence-1","extra":true}"#.as_slice(),
            br#"{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":""}"#.as_slice(),
            br#"{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"bad\u0001id"}"#.as_slice(),
            STATEMENT,
        ] {
            assert_error(
                block_on(state.execute(
                    &headers(Some(ORIGIN), Some(KEY)),
                    "acme",
                    None,
                    body,
                    build_provider_cost,
                )),
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            );
        }
        for body in [
            br#"{"version":2,"reason":"Reviewed provider statement","targetMonth":"2026-12","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","providerTotalMinor":1000,"evidenceId":"evidence-1","fxNumerator":36}"#.as_slice(),
            br#"{"version":2,"reason":"Reviewed provider statement","targetMonth":"2026-12","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","providerTotalMinor":1000}"#.as_slice(),
            COST,
        ] {
            assert_error(
                block_on(state.execute(
                    &headers(Some(ORIGIN), Some(KEY)),
                    "acme",
                    None,
                    body,
                    build_statement,
                )),
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            );
        }
    }

    #[test]
    fn rejects_domain_invalid_bodies() {
        let (state, _) = state();
        let bodies: Vec<Vec<u8>> = vec![
            br#"{"version":-1,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"evidence-1"}"#.to_vec(),
            br#"{"version":2,"reason":"no","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"evidence-1"}"#.to_vec(),
            br#"{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-13","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"evidence-1"}"#.to_vec(),
            format!(
                r#"{{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"{}","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"evidence-1"}}"#,
                "A".repeat(64)
            )
            .into_bytes(),
            br#"{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"evidence-1"}"#.to_vec(),
            br#"{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"usd","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"evidence-1"}"#.to_vec(),
            br#"{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":-1,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"evidence-1"}"#.to_vec(),
            br#"{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":0,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"evidence-1"}"#.to_vec(),
            br#"{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":0,"providerCostSatang":36000,"evidenceId":"evidence-1"}"#.to_vec(),
            br#"{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":100000001,"evidenceId":"evidence-1"}"#.to_vec(),
            format!(
                r#"{{"version":2,"reason":"Reviewed provider invoice and FX","targetMonth":"2026-12","sourceKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","originalMinor":1000,"fxNumerator":36,"fxDenominator":1,"providerCostSatang":36000,"evidenceId":"{}"}}"#,
                "e".repeat(101)
            )
            .into_bytes(),
        ];
        for body in &bodies {
            assert_error(
                block_on(state.execute(
                    &headers(Some(ORIGIN), Some(KEY)),
                    "acme",
                    None,
                    body,
                    build_provider_cost,
                )),
                StatusCode::UNPROCESSABLE_ENTITY,
                DOMAIN_INVALID,
            );
        }
        for body in [
            br#"{"version":2,"reason":"Reviewed provider statement","targetMonth":"2026-12","provider":"openai","statementId":"stmt-1","originalCurrency":"USD","providerTotalMinor":-1,"evidenceId":"evidence-1"}"#.as_slice(),
            br#"{"version":2,"reason":"Reviewed provider statement","targetMonth":"2026-12","provider":"openai","statementId":"stmt-1","originalCurrency":"US","providerTotalMinor":1000,"evidenceId":"evidence-1"}"#.as_slice(),
        ] {
            assert_error(
                block_on(state.execute(
                    &headers(Some(ORIGIN), Some(KEY)),
                    "acme",
                    None,
                    body,
                    build_statement,
                )),
                StatusCode::UNPROCESSABLE_ENTITY,
                DOMAIN_INVALID,
            );
        }
    }

    #[test]
    fn rejects_oversized_body() {
        let (state, _) = state();
        let oversized = vec![b'x'; BODY_LIMIT + 1];
        assert_error(
            block_on(state.execute(
                &headers(Some(ORIGIN), Some(KEY)),
                "acme",
                None,
                &oversized,
                build_provider_cost,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
    }

    #[test]
    fn backend_errors_pass_through_by_failure_kind() {
        for (error, status) in [
            (
                BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in to continue.",
                ),
                StatusCode::UNAUTHORIZED,
            ),
            (
                BusinessError::new(
                    FailureKind::Forbidden,
                    "ORIGIN_FORBIDDEN",
                    "Use the application origin.",
                ),
                StatusCode::FORBIDDEN,
            ),
            (
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."),
                StatusCode::NOT_FOUND,
            ),
            (
                BusinessError::new(
                    FailureKind::Conflict,
                    "PROVIDER_COST_UNVERIFIED",
                    "Match a successful Platform-key meter to verified provider cost first.",
                ),
                StatusCode::CONFLICT,
            ),
            (
                BusinessError::invalid(
                    "VALIDATION_FAILED",
                    "Use a valid provider evidence request.",
                ),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                BusinessError::new(
                    FailureKind::Unavailable,
                    "BILLING_TARGET_PROVIDER_SOURCE_INVALID",
                    "The native provider evidence response is unavailable.",
                ),
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ] {
            let expected = (error.code, error.message);
            let fake = with_error(error);
            assert_error(
                block_on(state_with(fake).execute(
                    &headers(Some(ORIGIN), Some(KEY)),
                    "acme",
                    None,
                    COST,
                    build_provider_cost,
                )),
                status,
                expected,
            );
        }
    }

    #[test]
    fn bad_receipts_become_source_invalid() {
        for data in [
            json!({"ok": false}),
            json!({"ok": true, "extra": 1}),
            json!(null),
            json!({"ok": 1}),
        ] {
            let fake = Arc::new(Fake {
                data,
                ..Fake::ok()
            });
            assert_error(
                block_on(state_with(fake).execute(
                    &headers(Some(ORIGIN), Some(KEY)),
                    "acme",
                    None,
                    COST,
                    build_provider_cost,
                )),
                StatusCode::SERVICE_UNAVAILABLE,
                SOURCE_INVALID,
            );
        }
    }

    #[test]
    fn configuration_requires_exact_distinct_registered_targets() {
        let fake = Arc::new(Fake::ok());
        let duplicate = BillingTargetProviderHttpState::new(vec![
            target(fake.clone()),
            target(fake.clone()),
        ])
        .err()
        .expect("duplicate target must be rejected");
        assert_eq!(
            (duplicate.kind, duplicate.code, duplicate.message),
            (
                FailureKind::InvalidInput,
                CONFIGURATION_INVALID.0,
                CONFIGURATION_INVALID.1
            )
        );
        for mutate in [
            (|t: &mut BillingTargetProviderHttpTarget| {
                t.origin = "https://app.erpxbrowser.test:8443".into()
            }) as fn(&mut BillingTargetProviderHttpTarget),
            (|t: &mut BillingTargetProviderHttpTarget| {
                t.origin = "https://app.erpxbrowser.test/path".into()
            }),
            (|t: &mut BillingTargetProviderHttpTarget| t.holding_slug = "ACME".into()),
            (|t: &mut BillingTargetProviderHttpTarget| t.holding_slug = "a".repeat(129)),
            (|t: &mut BillingTargetProviderHttpTarget| t.host = String::new()),
            (|t: &mut BillingTargetProviderHttpTarget| t.origin = String::new()),
        ] {
            let mut bad = target(fake.clone());
            mutate(&mut bad);
            let error = BillingTargetProviderHttpState::new(vec![bad])
                .err()
                .expect("invalid target must be rejected");
            assert_eq!(
                (error.kind, error.code, error.message),
                (
                    FailureKind::InvalidInput,
                    CONFIGURATION_INVALID.0,
                    CONFIGURATION_INVALID.1
                )
            );
        }
        assert!(billing_target_provider_router(vec![target(fake.clone())]).is_ok());
        assert!(
            billing_target_provider_router(vec![target(fake.clone()), target(fake)]).is_err()
        );
    }
}
