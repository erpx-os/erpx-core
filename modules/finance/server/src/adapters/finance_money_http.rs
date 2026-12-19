//! Owner-local HTTP ingress for the native Finance holdings money routes.
//!
//! Transport facts only: registered Host/Holding target, exact POST origin,
//! WorkContext resolution ordering, `Idempotency-Key` presence and shape,
//! bounded JSON parsing and the zod-equivalent body validation of the
//! retained TypeScript money route. Session resolution, `finance.approve`
//! authority, Company scope, purchase boundaries and the serializable owner
//! unit remain composition responsibilities supplied through the backend
//! trait; the router never mints a session, actor, Company scope or
//! permission. Every success body is the retained `{data}` envelope; the
//! money payloads carry no href fields, so the TypeScript
//! `canonicalDestinationLinks` rewriting is the identity here.
use crate::adapters::postgres_journal_facts::embedded_currency_rules;
use crate::domain::company_money::{
    ConversionInput, ConversionQuote, CurrencyRules, CurrencyScaleInput, ManualRate,
    ManualRateInput, MoneyContext, PreferenceInput, PreferenceResult, ScaleResult,
};
use crate::domain::money::js_trim;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    get, header, json,
    serde_json::{self, Value},
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Number};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 512 * 1024;
const IDEMPOTENCY_KEY: HeaderName = HeaderName::from_static("idempotency-key");

pub type FinanceMoneyHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Proof that composition resolved a current selected WorkContext. The
/// Company binding is revalidated inside every operation unit.
#[derive(Clone, Debug)]
pub struct ResolvedFinanceMoneyActor {
    pub company_id: String,
}

pub struct FinanceMoneyHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned session, authority and owner-unit adapter.
/// `resolve_actor` mirrors the retained route's `requireWorkContext` gate
/// and runs before key, body and subpath handling, as in TypeScript.
pub trait FinanceMoneyHttpBackend: Send + Sync {
    fn resolve_actor<'a>(
        &'a self,
        request: FinanceMoneyHttpRequest<'a>,
    ) -> FinanceMoneyHttpFuture<'a, ResolvedFinanceMoneyActor>;
    fn money_context<'a>(
        &'a self,
        request: FinanceMoneyHttpRequest<'a>,
    ) -> FinanceMoneyHttpFuture<'a, MoneyContext>;
    fn quote_conversion<'a>(
        &'a self,
        request: FinanceMoneyHttpRequest<'a>,
        input: ConversionInput,
    ) -> FinanceMoneyHttpFuture<'a, ConversionQuote>;
    fn save_preference<'a>(
        &'a self,
        request: FinanceMoneyHttpRequest<'a>,
        input: PreferenceInput,
        key: String,
    ) -> FinanceMoneyHttpFuture<'a, PreferenceResult>;
    fn confirm_rate<'a>(
        &'a self,
        request: FinanceMoneyHttpRequest<'a>,
        input: ManualRateInput,
        key: String,
    ) -> FinanceMoneyHttpFuture<'a, ManualRate>;
    fn configure_scale<'a>(
        &'a self,
        request: FinanceMoneyHttpRequest<'a>,
        input: CurrencyScaleInput,
        key: String,
    ) -> FinanceMoneyHttpFuture<'a, ScaleResult>;
}

pub struct FinanceMoneyHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceMoneyHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceMoneyOriginPolicy {
    Production,
    NonProduction,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceMoneyMethod {
    Get,
    Post,
}

pub struct FinanceMoneyHttpState {
    targets: BTreeMap<(String, String, String), FinanceMoneyHttpTarget>,
    rules: CurrencyRules,
}

struct ParsedTarget<'a> {
    target: &'a FinanceMoneyHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn money_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Money resource not found.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn money_invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_MONEY_REQUEST_INVALID",
        "Use the money context and conversion endpoints.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_MONEY_UNAVAILABLE",
        "The Finance money service is unavailable.",
    )
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn expected_object(type_name: &'static str) -> &'static str {
    match type_name {
        "array" => "Invalid input: expected object, received array",
        "string" => "Invalid input: expected object, received string",
        "number" => "Invalid input: expected object, received number",
        "boolean" => "Invalid input: expected object, received boolean",
        _ => "Invalid input: expected object, received null",
    }
}

fn expected_string(type_name: &'static str) -> &'static str {
    match type_name {
        "null" => "Invalid input: expected string, received null",
        "boolean" => "Invalid input: expected string, received boolean",
        "number" => "Invalid input: expected string, received number",
        "array" => "Invalid input: expected string, received array",
        _ => "Invalid input: expected string, received object",
    }
}

fn expected_number(type_name: &'static str) -> &'static str {
    match type_name {
        "null" => "Invalid input: expected number, received null",
        "boolean" => "Invalid input: expected number, received boolean",
        "string" => "Invalid input: expected number, received string",
        "array" => "Invalid input: expected number, received array",
        _ => "Invalid input: expected number, received object",
    }
}

fn expected_boolean(type_name: &'static str) -> &'static str {
    match type_name {
        "null" => "Invalid input: expected boolean, received null",
        "number" => "Invalid input: expected boolean, received number",
        "string" => "Invalid input: expected boolean, received string",
        "array" => "Invalid input: expected boolean, received array",
        _ => "Invalid input: expected boolean, received object",
    }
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
    (
        status_code(error.kind),
        Json(json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}

fn bounded(status: StatusCode, body: Value) -> Response {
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

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(money_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| money_invalid()))
        .transpose()
}

fn valid_origin(origin: &str, host: &str, policy: FinanceMoneyOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceMoneyOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_MONEY_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

impl FinanceMoneyHttpState {
    pub fn new(targets: Vec<FinanceMoneyHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceMoneyOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceMoneyHttpTarget>,
        policy: FinanceMoneyOriginPolicy,
    ) -> Result<Self, BusinessError> {
        let rules = embedded_currency_rules().map_err(|_| configuration_invalid())?;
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
                || target.host.contains('/')
                || target.host.contains(':')
                || !valid_origin(&target.origin, &target.host, policy)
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
                return Err(configuration_invalid());
            }
        }
        Ok(Self {
            targets: configured,
            rules,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let requested = unique_header(
            headers,
            HeaderName::from_static("x-erpx-context-company"),
        )?;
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
        Ok(ParsedTarget { target, host })
    }

    fn request<'a>(
        parsed: &ParsedTarget<'a>,
        headers: &'a HeaderMap,
    ) -> FinanceMoneyHttpRequest<'a> {
        FinanceMoneyHttpRequest {
            host: parsed.host,
            holding_slug: &parsed.target.holding_slug,
            headers,
        }
    }

    /// Exact money handler used by both the Router and owner tests. Query
    /// strings are ignored, as the retained TypeScript route ignores them.
    pub async fn money(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        method: FinanceMoneyMethod,
        rest: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .money_inner(headers, holding_slug, method, rest, body)
            .await
        {
            Ok((status, data)) => bounded(status, json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn money_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        method: FinanceMoneyMethod,
        rest: Option<&str>,
        body: &[u8],
    ) -> Result<(StatusCode, Value), BusinessError> {
        let segments: Vec<String> = rest
            .unwrap_or_default()
            .split('/')
            .filter(|segment| !segment.is_empty())
            .map(str::to_owned)
            .collect();
        let parsed = self.target(headers, holding_slug)?;
        if method == FinanceMoneyMethod::Get && !segments.is_empty() {
            return Err(money_not_found());
        }
        if method == FinanceMoneyMethod::Post
            && unique_header(headers, header::ORIGIN)?
                .is_some_and(|origin| origin != parsed.target.origin)
        {
            return Err(origin_forbidden());
        }
        let backend = &parsed.target.backend;
        backend
            .resolve_actor(Self::request(&parsed, headers))
            .await?;
        if method == FinanceMoneyMethod::Get {
            let context = backend
                .money_context(Self::request(&parsed, headers))
                .await?;
            return Ok((
                StatusCode::OK,
                serde_json::to_value(context).map_err(|_| unavailable())?,
            ));
        }
        let key = headers
            .get(IDEMPOTENCY_KEY)
            .and_then(|value| value.to_str().ok())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required."))?
            .to_owned();
        let value: Value = serde_json::from_slice(body)
            .map_err(|_| invalid("INVALID_JSON", "Use a JSON body."))?;
        if segments.len() != 1 {
            return Err(money_not_found());
        }
        match segments[0].as_str() {
            "preference" => {
                let input = parse_preference(&value, &self.rules)?;
                check_command_key(&key)?;
                let result = backend
                    .save_preference(Self::request(&parsed, headers), input, key)
                    .await?;
                Ok((
                    StatusCode::OK,
                    serde_json::to_value(result).map_err(|_| unavailable())?,
                ))
            }
            "convert" => {
                let input = parse_conversion(&value, &self.rules)?;
                let quote = backend
                    .quote_conversion(Self::request(&parsed, headers), input)
                    .await?;
                Ok((
                    StatusCode::OK,
                    serde_json::to_value(quote).map_err(|_| unavailable())?,
                ))
            }
            "rates" => {
                let input = parse_manual_rate(&value, &self.rules)?;
                check_command_key(&key)?;
                let rate = backend
                    .confirm_rate(Self::request(&parsed, headers), input, key)
                    .await?;
                Ok((
                    StatusCode::CREATED,
                    serde_json::to_value(rate).map_err(|_| unavailable())?,
                ))
            }
            "scales" => {
                let input = parse_currency_scale(&value, &self.rules)?;
                check_command_key(&key)?;
                let scale = backend
                    .configure_scale(Self::request(&parsed, headers), input, key)
                    .await?;
                Ok((
                    StatusCode::OK,
                    serde_json::to_value(scale).map_err(|_| unavailable())?,
                ))
            }
            _ => Err(money_not_found()),
        }
    }
}

fn check_command_key(key: &str) -> Result<(), BusinessError> {
    if (8..=180).contains(&key.chars().count())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
    {
        Ok(())
    } else {
        Err(invalid(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        ))
    }
}

async fn money_serve(
    state: &FinanceMoneyHttpState,
    slug: &str,
    method: FinanceMoneyMethod,
    rest: Option<&str>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = match to_bytes(body, BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(_) => return error_response(invalid("INVALID_JSON", "Use a JSON body.")),
    };
    state
        .money(&parts.headers, slug, method, rest, &bytes)
        .await
}

async fn money_root_get(
    State(state): State<Arc<FinanceMoneyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    money_serve(&state, &slug, FinanceMoneyMethod::Get, None, request).await
}

async fn money_root_post(
    State(state): State<Arc<FinanceMoneyHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    money_serve(&state, &slug, FinanceMoneyMethod::Post, None, request).await
}

async fn money_rest_get(
    State(state): State<Arc<FinanceMoneyHttpState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    money_serve(&state, &slug, FinanceMoneyMethod::Get, Some(&rest), request).await
}

async fn money_rest_post(
    State(state): State<Arc<FinanceMoneyHttpState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    money_serve(
        &state,
        &slug,
        FinanceMoneyMethod::Post,
        Some(&rest),
        request,
    )
    .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_money_http_router(
    targets: Vec<FinanceMoneyHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_money_http_router_with_origin_policy(targets, FinanceMoneyOriginPolicy::Production)
}

pub fn finance_money_http_router_with_origin_policy(
    targets: Vec<FinanceMoneyHttpTarget>,
    policy: FinanceMoneyOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceMoneyHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/money",
            get(money_root_get).post(money_root_post),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/money/{*rest}",
            get(money_rest_get).post(money_rest_post),
        )
        .with_state(Arc::new(state)))
}

fn json_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn as_object<'a>(
    value: &'a Value,
    code: &'static str,
) -> Result<&'a Map<String, Value>, BusinessError> {
    value
        .as_object()
        .ok_or_else(|| invalid(code, expected_object(json_type_name(value))))
}

fn req_string(
    obj: &Map<String, Value>,
    key: &str,
    code: &'static str,
) -> Result<String, BusinessError> {
    match obj.get(key) {
        None => Err(invalid(
            code,
            "Invalid input: expected string, received undefined",
        )),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(other) => Err(invalid(code, expected_string(json_type_name(other)))),
    }
}

fn check_currency(
    rules: &CurrencyRules,
    value: &str,
    code: &'static str,
) -> Result<(), BusinessError> {
    if value.chars().count() != 3 || !value.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(invalid(
            code,
            "Invalid string: must match pattern /^[A-Z]{3}$/",
        ));
    }
    if !rules.contains(value) {
        return Err(invalid(code, "Use a current ISO 4217 code."));
    }
    Ok(())
}

fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return false;
    }
    let Ok(year) = value[0..4].parse::<i32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<u32>() else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    (1..=days).contains(&day)
}

fn valid_rate_decimal(value: &str) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    if whole.is_empty() || whole.chars().count() > 20 || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    match fraction {
        None => true,
        Some(fraction) => {
            !fraction.is_empty()
                && fraction.chars().count() <= 18
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
    }
}

fn valid_amount_decimal(value: &str) -> bool {
    let digits = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    if whole.is_empty() || whole.chars().count() > 26 || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    match fraction {
        None => true,
        Some(fraction) => {
            !fraction.is_empty()
                && fraction.chars().count() <= 12
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
    }
}

fn parse_preference(
    value: &Value,
    rules: &CurrencyRules,
) -> Result<PreferenceInput, BusinessError> {
    let code = "INVALID_CURRENCY";
    let obj = as_object(value, code)?;
    let currency = req_string(obj, "currency", code)?;
    check_currency(rules, &currency, code)?;
    Ok(PreferenceInput { currency })
}

fn parse_manual_rate(
    value: &Value,
    rules: &CurrencyRules,
) -> Result<ManualRateInput, BusinessError> {
    let code = "INVALID_FX_RATE";
    let obj = as_object(value, code)?;
    let currency = req_string(obj, "currency", code)?;
    check_currency(rules, &currency, code)?;
    if currency == "USD" {
        return Err(invalid(code, "USD has a fixed rate of 1."));
    }
    let effective_date = req_string(obj, "effectiveDate", code)?;
    if !valid_iso_date(&effective_date) {
        return Err(invalid(code, "Invalid ISO date"));
    }
    let currency_per_usd = req_string(obj, "currencyPerUsd", code)?;
    if !valid_rate_decimal(&currency_per_usd) {
        return Err(invalid(
            code,
            "Enter a positive decimal rate with at most 20 whole digits and 18 decimal places.",
        ));
    }
    let note = match obj.get("note") {
        None => String::new(),
        Some(Value::String(text)) => {
            let trimmed = js_trim(text);
            if trimmed.chars().count() > 500 {
                return Err(invalid(
                    code,
                    "Too big: expected string to have <=500 characters",
                ));
            }
            trimmed.to_owned()
        }
        Some(other) => {
            return Err(invalid(code, expected_string(json_type_name(other))));
        }
    };
    Ok(ManualRateInput {
        currency,
        effective_date,
        currency_per_usd,
        note,
    })
}

fn parse_currency_scale(
    value: &Value,
    rules: &CurrencyRules,
) -> Result<CurrencyScaleInput, BusinessError> {
    let code = "INVALID_CURRENCY_SCALE";
    let obj = as_object(value, code)?;
    let currency = req_string(obj, "currency", code)?;
    check_currency(rules, &currency, code)?;
    let scale = match obj.get("scale") {
        None => {
            return Err(invalid(
                code,
                "Invalid input: expected number, received undefined",
            ));
        }
        Some(Value::Number(number)) => parse_scale_number(number, code)?,
        Some(other) => {
            return Err(invalid(code, expected_number(json_type_name(other))));
        }
    };
    Ok(CurrencyScaleInput { currency, scale })
}

fn parse_scale_number(number: &Number, code: &'static str) -> Result<i64, BusinessError> {
    // zod v4 check order for .int().min(0).max(12): safe-integer bound,
    // then integer, then range. Boundary 9007199254740991 itself is safe
    // and falls through to the <=12 message in TypeScript.
    const MAX_SAFE: i64 = 9_007_199_254_740_991;
    let scale: i64 = if let Some(value) = number.as_i64() {
        if value > MAX_SAFE {
            return Err(invalid(
                code,
                "Too big: expected int to be <=9007199254740991",
            ));
        }
        if value < -MAX_SAFE {
            return Err(invalid(
                code,
                "Too small: expected int to be >=-9007199254740991",
            ));
        }
        value
    } else if let Some(value) = number.as_u64() {
        if value > MAX_SAFE as u64 {
            return Err(invalid(
                code,
                "Too big: expected int to be <=9007199254740991",
            ));
        }
        value as i64
    } else if let Some(value) = number.as_f64() {
        // 9007199254740991.0 is not representable in f64; it rounds to
        // 9007199254740992.0, which JavaScript also reads as unsafe.
        if value >= 9_007_199_254_740_992.0 {
            return Err(invalid(
                code,
                "Too big: expected int to be <=9007199254740991",
            ));
        }
        if value <= -9_007_199_254_740_992.0 {
            return Err(invalid(
                code,
                "Too small: expected int to be >=-9007199254740991",
            ));
        }
        if value.fract() != 0.0 {
            return Err(invalid(
                code,
                "Invalid input: expected int, received number",
            ));
        }
        if !(0.0..=12.0).contains(&value) {
            return Err(if value < 0.0 {
                invalid(code, "Too small: expected number to be >=0")
            } else {
                invalid(code, "Too big: expected number to be <=12")
            });
        }
        value as i64
    } else {
        return Err(invalid(
            code,
            "Invalid input: expected int, received number",
        ));
    };
    if scale < 0 {
        return Err(invalid(code, "Too small: expected number to be >=0"));
    }
    if scale > 12 {
        return Err(invalid(code, "Too big: expected number to be <=12"));
    }
    Ok(scale)
}

fn parse_conversion(
    value: &Value,
    rules: &CurrencyRules,
) -> Result<ConversionInput, BusinessError> {
    let code = "INVALID_CONVERSION";
    let obj = as_object(value, code)?;
    let amount = req_string(obj, "amount", code)?;
    if !valid_amount_decimal(&amount) {
        return Err(invalid(
            code,
            "Invalid string: must match pattern /^-?\\d{1,26}(?:\\.\\d{1,12})?$/",
        ));
    }
    let currency = req_string(obj, "currency", code)?;
    check_currency(rules, &currency, code)?;
    let target_currency = req_string(obj, "targetCurrency", code)?;
    check_currency(rules, &target_currency, code)?;
    let transaction_date = req_string(obj, "transactionDate", code)?;
    if !valid_iso_date(&transaction_date) {
        return Err(invalid(code, "Invalid ISO date"));
    }
    let require_rate = match obj.get("requireRate") {
        None => false,
        Some(Value::Bool(flag)) => *flag,
        Some(other) => {
            return Err(invalid(code, expected_boolean(json_type_name(other))));
        }
    };
    Ok(ConversionInput {
        amount,
        currency,
        target_currency,
        transaction_date,
        require_rate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::company_money::{ConvertedAmount, CurrencyView, MoneyAmount};
    use std::collections::BTreeMap as Map;

    struct FakeBackend {
        error: Option<(FailureKind, &'static str, &'static str)>,
        resolve_error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FakeBackend {
        fn ok() -> Self {
            Self {
                error: None,
                resolve_error: None,
            }
        }
        fn fail(&self) -> Option<BusinessError> {
            self.error
                .map(|(kind, code, message)| BusinessError::new(kind, code, message))
        }
    }

    fn sample_rate() -> ManualRate {
        ManualRate {
            id: "fx-1".to_owned(),
            currency: "THB".to_owned(),
            effective_date: "2026-07-01".to_owned(),
            currency_per_usd: "36".to_owned(),
            confirmed_at: 1736,
        }
    }

    impl FinanceMoneyHttpBackend for FakeBackend {
        fn resolve_actor<'a>(
            &'a self,
            _request: FinanceMoneyHttpRequest<'a>,
        ) -> FinanceMoneyHttpFuture<'a, ResolvedFinanceMoneyActor> {
            Box::pin(async move {
                match self.resolve_error {
                    Some((kind, code, message)) => Err(BusinessError::new(kind, code, message)),
                    None => Ok(ResolvedFinanceMoneyActor {
                        company_id: "co-1".to_owned(),
                    }),
                }
            })
        }

        fn money_context<'a>(
            &'a self,
            _request: FinanceMoneyHttpRequest<'a>,
        ) -> FinanceMoneyHttpFuture<'a, MoneyContext> {
            Box::pin(async move {
                if let Some(error) = self.fail() {
                    return Err(error);
                }
                Ok(MoneyContext {
                    company_id: "co-1".to_owned(),
                    default_currency: "USD".to_owned(),
                    display_currency: "THB".to_owned(),
                    scales: Map::from([("USD".to_owned(), 2)]),
                    rates: vec![sample_rate()],
                    currencies: vec![CurrencyView {
                        code: "USD".to_owned(),
                        name: "US Dollar".to_owned(),
                        scale: Some(2),
                    }],
                    can_confirm_rate: true,
                })
            })
        }

        fn quote_conversion<'a>(
            &'a self,
            _request: FinanceMoneyHttpRequest<'a>,
            _input: ConversionInput,
        ) -> FinanceMoneyHttpFuture<'a, ConversionQuote> {
            Box::pin(async move {
                if let Some(error) = self.fail() {
                    return Err(error);
                }
                Ok(ConversionQuote {
                    original: MoneyAmount {
                        amount: "100.00".to_owned(),
                        currency: "USD".to_owned(),
                        scale: 2,
                    },
                    converted: Some(ConvertedAmount {
                        amount: "3600.00".to_owned(),
                        currency: "THB".to_owned(),
                        scale: 2,
                        source_rate_version: Some("USD".to_owned()),
                        target_rate_version: Some("fx-1".to_owned()),
                        used_latest_fallback: false,
                        reference_only: false,
                    }),
                })
            })
        }

        fn save_preference<'a>(
            &'a self,
            _request: FinanceMoneyHttpRequest<'a>,
            input: PreferenceInput,
            _key: String,
        ) -> FinanceMoneyHttpFuture<'a, PreferenceResult> {
            Box::pin(async move {
                if let Some(error) = self.fail() {
                    return Err(error);
                }
                Ok(PreferenceResult {
                    currency: input.currency,
                })
            })
        }

        fn confirm_rate<'a>(
            &'a self,
            _request: FinanceMoneyHttpRequest<'a>,
            input: ManualRateInput,
            _key: String,
        ) -> FinanceMoneyHttpFuture<'a, ManualRate> {
            Box::pin(async move {
                if let Some(error) = self.fail() {
                    return Err(error);
                }
                Ok(ManualRate {
                    id: "fx-1".to_owned(),
                    currency: input.currency,
                    effective_date: input.effective_date,
                    currency_per_usd: input.currency_per_usd,
                    confirmed_at: 1736,
                })
            })
        }

        fn configure_scale<'a>(
            &'a self,
            _request: FinanceMoneyHttpRequest<'a>,
            input: CurrencyScaleInput,
            _key: String,
        ) -> FinanceMoneyHttpFuture<'a, ScaleResult> {
            Box::pin(async move {
                if let Some(error) = self.fail() {
                    return Err(error);
                }
                Ok(ScaleResult {
                    currency: input.currency,
                    scale: input.scale,
                })
            })
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceMoneyHttpState {
        FinanceMoneyHttpState::new(vec![FinanceMoneyHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            company_id: "acme-co".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(backend),
        }])
        .unwrap()
    }

    fn headers(host: Option<&str>, origin: Option<&str>, key: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(host) = host {
            headers.insert("host", HeaderValue::from_str(host).unwrap());
        }
        if let Some(origin) = origin {
            headers.insert("origin", HeaderValue::from_str(origin).unwrap());
        }
        if let Some(key) = key {
            headers.insert("idempotency-key", HeaderValue::from_str(key).unwrap());
        }
        headers
    }

    async fn body_text(response: Response) -> (StatusCode, HeaderMap, String) {
        let status = response.status();
        let response_headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (
            status,
            response_headers,
            String::from_utf8(bytes.to_vec()).unwrap(),
        )
    }

    const GOOD_HOST: Option<&str> = Some("acme.jesadakorn.com");
    const GOOD_ORIGIN: Option<&str> = Some("https://acme.jesadakorn.com");
    const GOOD_KEY: Option<&str> = Some("money-key-001");

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        let target = || FinanceMoneyHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            company_id: "acme-co".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(FakeBackend::ok()),
        };
        assert!(FinanceMoneyHttpState::new(vec![target()]).is_ok());
        let mut beacon = target();
        beacon.company_id = "beacon-co".to_owned();
        assert!(FinanceMoneyHttpState::new(vec![target(), beacon]).is_ok());
        let duplicate = match FinanceMoneyHttpState::new(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(duplicate.code, "FINANCE_MONEY_HTTP_CONFIGURATION_INVALID");
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceMoneyHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(error.code, "FINANCE_MONEY_HTTP_CONFIGURATION_INVALID");
    }

    #[tokio::test]
    async fn routes_by_context_company_and_rejects_closed() {
        fn company_headers(company: Option<&str>) -> HeaderMap {
            let mut headers = headers(GOOD_HOST, GOOD_ORIGIN, None);
            if let Some(company) = company {
                headers.insert("x-erpx-context-company", company.parse().unwrap());
            }
            headers
        }
        let target = |company_id: &str, backend: FakeBackend| FinanceMoneyHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            company_id: company_id.to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(backend),
        };
        let state = FinanceMoneyHttpState::new(vec![
            target("acme-co", FakeBackend::ok()),
            target(
                "beacon-co",
                FakeBackend {
                    error: None,
                    resolve_error: Some((
                        FailureKind::Forbidden,
                        "BEACON_ACTOR_DENIED",
                        "Beacon actor denied.",
                    )),
                },
            ),
        ])
        .unwrap();
        let (status, _headers, _body) = body_text(
            state
                .money(
                    &company_headers(Some("acme-co")),
                    "acme",
                    FinanceMoneyMethod::Get,
                    None,
                    b"",
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _headers, body) = body_text(
            state
                .money(
                    &company_headers(Some("beacon-co")),
                    "acme",
                    FinanceMoneyMethod::Get,
                    None,
                    b"",
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            body,
            r#"{"error":{"code":"BEACON_ACTOR_DENIED","message":"Beacon actor denied."}}"#
        );
        let (status, _headers, body) = body_text(
            state
                .money(
                    &company_headers(Some("other-co")),
                    "acme",
                    FinanceMoneyMethod::Get,
                    None,
                    b"",
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            body,
            r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"Your work role changed. Reload and review before submitting."}}"#
        );
        let (status, _headers, body) = body_text(
            state
                .money(
                    &company_headers(None),
                    "acme",
                    FinanceMoneyMethod::Get,
                    None,
                    b"",
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            body,
            r#"{"error":{"code":"WORK_COMPANY_REQUIRED","message":"Select the Company before reading this Holding workspace."}}"#
        );
    }

    #[tokio::test]
    async fn get_context_pins_exact_body_and_headers() {
        let state = fake_state(FakeBackend::ok());
        let (status, response_headers, body) = body_text(
            state
                .money(
                    &headers(GOOD_HOST, GOOD_ORIGIN, None),
                    "acme",
                    FinanceMoneyMethod::Get,
                    None,
                    b"",
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":{"canConfirmRate":true,"companyId":"co-1","currencies":[{"code":"USD","name":"US Dollar","scale":2}],"defaultCurrency":"USD","displayCurrency":"THB","rates":[{"confirmedAt":1736,"currency":"THB","currencyPerUsd":"36","effectiveDate":"2026-07-01","id":"fx-1"}],"scales":{"USD":2}}}"#
        );
        assert_eq!(response_headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(response_headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(response_headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[tokio::test]
    async fn get_with_subpath_pins_money_404_before_auth() {
        let mut backend = FakeBackend::ok();
        backend.resolve_error = Some((
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in to continue.",
        ));
        let state = fake_state(backend);
        let (status, _, body) = body_text(
            state
                .money(
                    &headers(GOOD_HOST, None, None),
                    "acme",
                    FinanceMoneyMethod::Get,
                    Some("bogus"),
                    b"",
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            r#"{"error":{"code":"NOT_FOUND","message":"Money resource not found."}}"#
        );
    }

    #[tokio::test]
    async fn post_ordering_pins_origin_then_key_then_json() {
        let state = fake_state(FakeBackend::ok());
        // Bad origin wins over a missing key.
        let (status, _, body) = body_text(
            state
                .money(
                    &headers(GOOD_HOST, Some("https://evil.example.com"), None),
                    "acme",
                    FinanceMoneyMethod::Post,
                    Some("preference"),
                    br#"{"currency":"THB"}"#,
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            body,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );
        // Missing key wins over invalid JSON and unknown subpaths.
        for rest in [Some("preference"), Some("bogus")] {
            let (status, _, body) = body_text(
                state
                    .money(
                        &headers(GOOD_HOST, GOOD_ORIGIN, None),
                        "acme",
                        FinanceMoneyMethod::Post,
                        rest,
                        b"not-json",
                    )
                    .await,
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{rest:?}");
            assert_eq!(
                body,
                r#"{"error":{"code":"IDEMPOTENCY_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#
            );
        }
        // Invalid JSON wins over the unknown-subpath 404.
        let (status, _, body) = body_text(
            state
                .money(
                    &headers(GOOD_HOST, GOOD_ORIGIN, GOOD_KEY),
                    "acme",
                    FinanceMoneyMethod::Post,
                    Some("bogus"),
                    b"not-json",
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body,
            r#"{"error":{"code":"INVALID_JSON","message":"Use a JSON body."}}"#
        );
        // Unknown subpath with a valid body pins the money 404.
        let (status, _, body) = body_text(
            state
                .money(
                    &headers(GOOD_HOST, GOOD_ORIGIN, GOOD_KEY),
                    "acme",
                    FinanceMoneyMethod::Post,
                    Some("bogus"),
                    br#"{}"#,
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            r#"{"error":{"code":"NOT_FOUND","message":"Money resource not found."}}"#
        );
    }

    #[tokio::test]
    async fn post_successes_pin_status_and_bodies() {
        let state = fake_state(FakeBackend::ok());
        let cases: Vec<(&str, &[u8], StatusCode, &str)> = vec![
            (
                "preference",
                br#"{"currency":"THB"}"#,
                StatusCode::OK,
                r#"{"data":{"currency":"THB"}}"#,
            ),
            (
                "convert",
                br#"{"amount":"100.00","currency":"USD","targetCurrency":"THB","transactionDate":"2026-09-29","requireRate":true}"#,
                StatusCode::OK,
                r#"{"data":{"converted":{"amount":"3600.00","currency":"THB","referenceOnly":false,"scale":2,"sourceRateVersion":"USD","targetRateVersion":"fx-1","usedLatestFallback":false},"original":{"amount":"100.00","currency":"USD","scale":2}}}"#,
            ),
            (
                "rates",
                br#"{"currency":"THB","effectiveDate":"2026-09-29","currencyPerUsd":"36","note":"manual rate"}"#,
                StatusCode::CREATED,
                r#"{"data":{"confirmedAt":1736,"currency":"THB","currencyPerUsd":"36","effectiveDate":"2026-09-29","id":"fx-1"}}"#,
            ),
            (
                "scales",
                br#"{"currency":"XAU","scale":6}"#,
                StatusCode::OK,
                r#"{"data":{"currency":"XAU","scale":6}}"#,
            ),
        ];
        for (rest, body_bytes, want_status, want_body) in cases {
            let (status, _, body) = body_text(
                state
                    .money(
                        &headers(GOOD_HOST, GOOD_ORIGIN, GOOD_KEY),
                        "acme",
                        FinanceMoneyMethod::Post,
                        Some(rest),
                        body_bytes,
                    )
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{rest}");
            assert_eq!(body, want_body, "{rest}");
        }
    }

    #[tokio::test]
    async fn post_zod_failures_pin_codes_and_first_messages() {
        let state = fake_state(FakeBackend::ok());
        let cases: Vec<(&str, &[u8], &str)> = vec![
            (
                "preference",
                br#"{"currency":"thb"}"#,
                r#"{"error":{"code":"INVALID_CURRENCY","message":"Invalid string: must match pattern /^[A-Z]{3}$/"}}"#,
            ),
            (
                "preference",
                br#"{"currency":"ZZZ"}"#,
                r#"{"error":{"code":"INVALID_CURRENCY","message":"Use a current ISO 4217 code."}}"#,
            ),
            (
                "rates",
                br#"{"currency":"USD","effectiveDate":"2026-09-29","currencyPerUsd":"1"}"#,
                r#"{"error":{"code":"INVALID_FX_RATE","message":"USD has a fixed rate of 1."}}"#,
            ),
            (
                "rates",
                br#"{"currency":"THB","effectiveDate":"2026-02-30","currencyPerUsd":"36"}"#,
                r#"{"error":{"code":"INVALID_FX_RATE","message":"Invalid ISO date"}}"#,
            ),
            (
                "preference",
                br#"{"currency":null}"#,
                r#"{"error":{"code":"INVALID_CURRENCY","message":"Invalid input: expected string, received null"}}"#,
            ),
            (
                "scales",
                br#"{"currency":"XAU","scale":1.5}"#,
                r#"{"error":{"code":"INVALID_CURRENCY_SCALE","message":"Invalid input: expected int, received number"}}"#,
            ),
            (
                "scales",
                br#"{"currency":"XAU","scale":9007199254740992}"#,
                r#"{"error":{"code":"INVALID_CURRENCY_SCALE","message":"Too big: expected int to be <=9007199254740991"}}"#,
            ),
            (
                "convert",
                br#"{"amount":"1","currency":"USD","targetCurrency":"THB","transactionDate":"2026-13-01"}"#,
                r#"{"error":{"code":"INVALID_CONVERSION","message":"Invalid ISO date"}}"#,
            ),
            (
                "rates",
                br#"{"currency":"THB","effectiveDate":"2026-09-29","currencyPerUsd":"-1"}"#,
                r#"{"error":{"code":"INVALID_FX_RATE","message":"Enter a positive decimal rate with at most 20 whole digits and 18 decimal places."}}"#,
            ),
            (
                "scales",
                br#"{"currency":"XAU","scale":13}"#,
                r#"{"error":{"code":"INVALID_CURRENCY_SCALE","message":"Too big: expected number to be <=12"}}"#,
            ),
            (
                "convert",
                br#"{"amount":"1.1234567890123","currency":"USD","targetCurrency":"THB","transactionDate":"2026-09-29"}"#,
                r#"{"error":{"code":"INVALID_CONVERSION","message":"Invalid string: must match pattern /^-?\\d{1,26}(?:\\.\\d{1,12})?$/"}}"#,
            ),
        ];
        for (rest, body_bytes, want_body) in cases {
            let (status, _, body) = body_text(
                state
                    .money(
                        &headers(GOOD_HOST, GOOD_ORIGIN, GOOD_KEY),
                        "acme",
                        FinanceMoneyMethod::Post,
                        Some(rest),
                        body_bytes,
                    )
                    .await,
            )
            .await;
            assert_eq!(
                status,
                StatusCode::UNPROCESSABLE_ENTITY,
                "{rest} {body_bytes:?}"
            );
            assert_eq!(body, want_body, "{rest}");
        }
        // A short mutating-action key fails the command-key shape check after
        // body validation; convert never checks the shape.
        let (status, _, body) = body_text(
            state
                .money(
                    &headers(GOOD_HOST, GOOD_ORIGIN, Some("short")),
                    "acme",
                    FinanceMoneyMethod::Post,
                    Some("preference"),
                    br#"{"currency":"THB"}"#,
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body,
            r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}"#
        );
    }

    #[tokio::test]
    async fn backend_errors_pass_through_with_kind_status_mapping() {
        let cases: Vec<((FailureKind, &'static str, &'static str), StatusCode, &str)> = vec![
            (
                (
                    FailureKind::Forbidden,
                    "PERMISSION_REQUIRED",
                    "Your selected role does not grant this permission.",
                ),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
            ),
            (
                (
                    FailureKind::Forbidden,
                    "COMPANY_FINANCE_REQUIRED",
                    "A company-level Finance approver must confirm rates shared across the company.",
                ),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"COMPANY_FINANCE_REQUIRED","message":"A company-level Finance approver must confirm rates shared across the company."}}"#,
            ),
            (
                (
                    FailureKind::Conflict,
                    "CURRENCY_SCALE_LOCKED",
                    "Currency precision cannot change after setup.",
                ),
                StatusCode::CONFLICT,
                r#"{"error":{"code":"CURRENCY_SCALE_LOCKED","message":"Currency precision cannot change after setup."}}"#,
            ),
        ];
        for (error, want_status, want_body) in cases {
            let state = fake_state(FakeBackend {
                error: Some(error),
                resolve_error: None,
            });
            let (status, _, body) = body_text(
                state
                    .money(
                        &headers(GOOD_HOST, GOOD_ORIGIN, GOOD_KEY),
                        "acme",
                        FinanceMoneyMethod::Post,
                        Some("rates"),
                        br#"{"currency":"THB","effectiveDate":"2026-09-29","currencyPerUsd":"36"}"#,
                    )
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }

    #[test]
    fn parsers_pin_dates_decimals_note_and_scale_bounds() {
        assert!(valid_iso_date("2024-02-29"));
        assert!(!valid_iso_date("2023-02-29"));
        assert!(!valid_iso_date("2026-02-30"));
        assert!(!valid_iso_date("2026-13-01"));
        assert!(!valid_iso_date("2026-9-29"));
        assert!(valid_rate_decimal("0"));
        assert!(valid_rate_decimal(&"1".repeat(20)));
        assert!(!valid_rate_decimal(&"1".repeat(21)));
        assert!(valid_rate_decimal(&format!("1.{}", "1".repeat(18))));
        assert!(!valid_rate_decimal(&format!("1.{}", "1".repeat(19))));
        assert!(!valid_rate_decimal("1."));
        assert!(!valid_rate_decimal(".5"));
        assert!(valid_amount_decimal("-123.456"));
        assert!(!valid_amount_decimal("-"));
        assert!(!valid_amount_decimal("123456789012345678901234567"));

        let rules = embedded_currency_rules().unwrap();
        let trimmed = parse_manual_rate(
            &json!({"currency": "THB", "effectiveDate": "2026-09-29", "currencyPerUsd": "36", "note": "  reviewed  "}),
            &rules,
        )
        .unwrap();
        assert_eq!(trimmed.note, "reviewed");
        let defaulted = parse_manual_rate(
            &json!({"currency": "THB", "effectiveDate": "2026-09-29", "currencyPerUsd": "36"}),
            &rules,
        )
        .unwrap();
        assert_eq!(defaulted.note, "");

        assert_eq!(
            parse_currency_scale(&json!({"currency": "XAU", "scale": 6.0}), &rules)
                .unwrap()
                .scale,
            6
        );
        assert_eq!(
            parse_currency_scale(&json!({"currency": "XAU", "scale": 1.5}), &rules)
                .unwrap_err()
                .code,
            "INVALID_CURRENCY_SCALE"
        );
        assert_eq!(
            parse_currency_scale(&json!({"currency": "XAU", "scale": -1}), &rules)
                .unwrap_err()
                .message,
            "Too small: expected number to be >=0"
        );
        // zod v4 defaults pinned from the N275 G1a goldens: wrong-type
        // prefix, int-before-range, safe-integer bound, code-point note.
        assert_eq!(
            parse_preference(&json!({"currency": 42}), &rules)
                .unwrap_err()
                .message,
            "Invalid input: expected string, received number"
        );
        assert_eq!(
            parse_preference(&json!([]), &rules).unwrap_err().message,
            "Invalid input: expected object, received array"
        );
        assert_eq!(
            parse_currency_scale(&json!({"currency": "XAU", "scale": -1.5}), &rules)
                .unwrap_err()
                .message,
            "Invalid input: expected int, received number"
        );
        assert_eq!(
            parse_currency_scale(
                &json!({"currency": "XAU", "scale": 9007199254740991u64}),
                &rules
            )
            .unwrap_err()
            .message,
            "Too big: expected number to be <=12"
        );
        assert_eq!(
            parse_currency_scale(
                &serde_json::from_str::<Value>(
                    "{\"currency\":\"XAU\",\"scale\":100000000000000000000}"
                )
                .unwrap(),
                &rules
            )
            .unwrap_err()
            .message,
            "Too big: expected int to be <=9007199254740991"
        );
        assert_eq!(
            parse_currency_scale(
                &serde_json::from_str::<Value>(
                    "{\"currency\":\"XAU\",\"scale\":-100000000000000000000}"
                )
                .unwrap(),
                &rules
            )
            .unwrap_err()
            .message,
            "Too small: expected int to be >=-9007199254740991"
        );
        let emoji_note = format!("{}\u{1F600}", "a".repeat(499));
        let emoji_ok = parse_manual_rate(
            &json!({"currency": "THB", "effectiveDate": "2026-09-29", "currencyPerUsd": "36", "note": emoji_note}),
            &rules,
        )
        .unwrap();
        assert_eq!(emoji_ok.note.chars().count(), 500);
        let too_long = format!("{}\u{1F600}", "a".repeat(500));
        assert_eq!(
            parse_manual_rate(
                &json!({"currency": "THB", "effectiveDate": "2026-09-29", "currencyPerUsd": "36", "note": too_long}),
                &rules,
            )
            .unwrap_err()
            .message,
            "Too big: expected string to have <=500 characters"
        );
    }
}
