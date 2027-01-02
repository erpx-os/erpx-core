//! Native Platform AI-gateway HTTP ingress.
//!
//! Transport facts only: one registered Host target, the retained
//! `/api/v1/platform/billing/ai-gateway` path, a bounded JSON body and the
//! exact application origin for mutations. Current Platform authority, the
//! target Holding database, policy/statement/cost effects and audit remain
//! composition and owner responsibilities behind the backend trait.
//!
//! Policy changes use the retained `expectedUpdatedAt` compare-and-set and
//! statement/cost writes are immutable inserts with exact-replay equality, so
//! no separate command-receipt namespace is introduced here.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const HOLDING_LIMIT: usize = 128;

pub type AiGatewayHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiGatewayStatementInput {
    pub id: String,
    pub provider: String,
    pub month: String,
    pub currency: String,
    pub amount_minor: i64,
    pub statement_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiGatewayCostInput {
    pub request_id: String,
    pub provider_statement_id: String,
    pub currency: String,
    pub amount_minor: i64,
    pub thb_satang: i64,
    pub fx_evidence_ref: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiGatewayHttpCommand {
    SetEnabled(crate::gateway::domain_gateway::AiSetEnabledInput),
    UpdateLimits(crate::gateway::domain_gateway::AiPolicyChange),
    RecordStatement(AiGatewayStatementInput),
    RecordCost(AiGatewayCostInput),
    Reconcile(String),
}

pub struct AiGatewayHttpReadRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub holding_id: HoldingId,
}

pub struct AiGatewayHttpCommandRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub holding_id: HoldingId,
    pub command: AiGatewayHttpCommand,
}

pub trait AiGatewayHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: AiGatewayHttpReadRequest<'a>,
    ) -> AiGatewayHttpFuture<'a, serde_json::Value>;
    fn command<'a>(
        &'a self,
        request: AiGatewayHttpCommandRequest<'a>,
    ) -> AiGatewayHttpFuture<'a, serde_json::Value>;
}

pub struct AiGatewayHttpTarget {
    pub host: String,
    pub origin: String,
    pub backend: Arc<dyn AiGatewayHttpBackend>,
}

struct AiGatewayHttpState {
    targets: BTreeMap<String, AiGatewayHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "AI_GATEWAY_REQUEST_INVALID",
        "Use one bounded AI-gateway request.",
    )
}
fn holding_required() -> BusinessError {
    BusinessError::invalid("HOLDING_REQUIRED", "Select a Customer Holding.")
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "AI_GATEWAY_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn valid_holding(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= HOLDING_LIMIT
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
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
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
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
fn bounded(body: serde_json::Value, created: bool) -> Response {
    let mut response = (
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(body),
    )
        .into_response();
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
fn respond(result: Result<serde_json::Value, BusinessError>, created: bool) -> Response {
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data}), created),
        Err(error) => error_response(error),
    }
}
fn host(headers: &HeaderMap) -> Result<String, BusinessError> {
    let mut values = headers.get_all(header::HOST).iter();
    let value = values.next().ok_or_else(missing)?;
    if values.next().is_some() {
        return Err(malformed());
    }
    let value = value.to_str().map_err(|_| malformed())?;
    if value.is_empty() || value.chars().count() > 255 {
        return Err(malformed());
    }
    Ok(value.to_owned())
}
fn target<'a>(
    state: &'a AiGatewayHttpState,
    headers: &HeaderMap,
) -> Result<&'a AiGatewayHttpTarget, BusinessError> {
    state.targets.get(&host(headers)?).ok_or_else(missing)
}
fn require_origin(
    target: &AiGatewayHttpTarget,
    headers: &HeaderMap,
    mutation: bool,
) -> Result<(), BusinessError> {
    let mut values = headers.get_all(header::ORIGIN).iter();
    let origin = values
        .next()
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()?;
    if values.next().is_some() {
        return Err(malformed());
    }
    if mutation && origin != Some(target.origin.as_str())
        || origin.is_some_and(|value| value != target.origin)
    {
        return Err(origin_forbidden());
    }
    Ok(())
}
enum Frame {
    Object {
        key: bool,
        seen: BTreeSet<Vec<u16>>,
    },
    Array,
}

fn key_units(
    source: &str,
    start: usize,
    capture: bool,
) -> Result<(Option<Vec<u16>>, usize), BusinessError> {
    let bytes = source.as_bytes();
    let mut units = if capture { Some(Vec::new()) } else { None };
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => return Ok((units, at + 1)),
            b'\\' => {
                let escaped = *bytes.get(at + 1).ok_or_else(malformed)?;
                match escaped {
                    b'u' => {
                        let hex = source.get(at + 2..at + 6).ok_or_else(malformed)?;
                        if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                            return Err(malformed());
                        }
                        if let Some(units) = units.as_mut() {
                            units.push(u16::from_str_radix(hex, 16).map_err(|_| malformed())?);
                        }
                        at += 6;
                    }
                    b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {
                        if let Some(units) = units.as_mut() {
                            units.push(match escaped {
                                b'b' => 8,
                                b'f' => 12,
                                b'n' => 10,
                                b'r' => 13,
                                b't' => 9,
                                other => u16::from(other),
                            });
                        }
                        at += 2;
                    }
                    _ => return Err(malformed()),
                }
            }
            0..=31 => return Err(malformed()),
            _ => {
                let character = source[at..].chars().next().ok_or_else(malformed)?;
                if let Some(units) = units.as_mut() {
                    let mut pair = [0; 2];
                    units.extend_from_slice(character.encode_utf16(&mut pair));
                }
                at += character.len_utf8();
            }
        }
    }
    Err(malformed())
}

fn dup_keys(body: &[u8]) -> Result<(), BusinessError> {
    let source = std::str::from_utf8(body).map_err(|_| malformed())?;
    let bytes = source.as_bytes();
    let mut stack: Vec<Frame> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => {
                let is_key = matches!(stack.last(), Some(Frame::Object { key: true, .. }));
                let (units, next) = key_units(source, at, is_key)?;
                at = next;
                if is_key {
                    let units = units.ok_or_else(malformed)?;
                    match stack.last_mut() {
                        Some(Frame::Object { key: flag, seen }) => {
                            *flag = false;
                            if !seen.insert(units) {
                                return Err(malformed());
                            }
                        }
                        _ => return Err(malformed()),
                    }
                }
            }
            b'{' => {
                if stack.len() >= 128 {
                    return Err(malformed());
                }
                stack.push(Frame::Object {
                    key: true,
                    seen: BTreeSet::new(),
                });
                at += 1;
            }
            b'}' => {
                if !matches!(stack.pop(), Some(Frame::Object { .. })) {
                    return Err(malformed());
                }
                at += 1;
            }
            b'[' => {
                if stack.len() >= 128 {
                    return Err(malformed());
                }
                stack.push(Frame::Array);
                at += 1;
            }
            b']' => {
                if !matches!(stack.pop(), Some(Frame::Array)) {
                    return Err(malformed());
                }
                at += 1;
            }
            b',' => {
                if let Some(Frame::Object { key: flag, .. }) = stack.last_mut() {
                    *flag = true;
                }
                at += 1;
            }
            _ => at += 1,
        }
    }
    Ok(())
}

fn json_body<'a, T: Deserialize<'a>>(body: &'a [u8]) -> Result<T, BusinessError> {
    dup_keys(body)?;
    serde_json::from_slice(body).map_err(|_| malformed())
}
fn required_holding(value: &str) -> Result<HoldingId, BusinessError> {
    if !valid_holding(value) {
        return Err(holding_required());
    }
    HoldingId::new(value)
}
fn query_holding(request: &Request) -> Result<HoldingId, BusinessError> {
    let Some(raw) = request.uri().query() else {
        return Err(holding_required());
    };
    if raw.chars().count() > 512 {
        return Err(malformed());
    }
    let mut holding = None;
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name != "holdingId" || holding.is_some() {
            return Err(malformed());
        }
        holding = Some(value);
    }
    required_holding(holding.ok_or_else(holding_required)?)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetEnabledBody {
    holding_id: String,
    enabled: bool,
    expected_updated_at: i64,
    reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateLimitsBody {
    holding_id: String,
    enabled: bool,
    monthly_request_limit: i64,
    monthly_spend_cap_satang: i64,
    reservation_satang: i64,
    reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StatementBody {
    holding_id: String,
    id: String,
    provider: String,
    month: String,
    currency: String,
    amount_minor: i64,
    statement_digest: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CostBody {
    holding_id: String,
    request_id: String,
    provider_statement_id: String,
    currency: String,
    amount_minor: i64,
    thb_satang: i64,
    fx_evidence_ref: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReconcileBody {
    holding_id: String,
    statement_id: String,
}

fn statement_id(value: String) -> Result<String, BusinessError> {
    if value.is_empty() || value.chars().count() > 200 || value.chars().any(char::is_control) {
        return Err(malformed());
    }
    Ok(value)
}
fn thb_consistent(currency: &str, amount_minor: i64, thb_satang: i64) -> Result<(), BusinessError> {
    if currency == "THB" && amount_minor != thb_satang {
        return Err(malformed());
    }
    Ok(())
}

async fn read(State(state): State<Arc<AiGatewayHttpState>>, request: Request) -> Response {
    let headers = request.headers().clone();
    let result: Result<serde_json::Value, BusinessError> = async move {
        let target = target(&state, &headers)?;
        require_origin(target, &headers, false)?;
        let holding_id = query_holding(&request)?;
        target
            .backend
            .read(AiGatewayHttpReadRequest {
                host: &target.host,
                headers: &headers,
                holding_id,
            })
            .await
    }
    .await;
    respond(result, false)
}

async fn command(State(state): State<Arc<AiGatewayHttpState>>, request: Request) -> Response {
    dispatch(state, request, Vec::new()).await
}

async fn command_path(
    State(state): State<Arc<AiGatewayHttpState>>,
    Path(path): Path<String>,
    request: Request,
) -> Response {
    dispatch(
        state,
        request,
        path.split('/')
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect(),
    )
    .await
}

async fn dispatch(state: Arc<AiGatewayHttpState>, request: Request, path: Vec<String>) -> Response {
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(malformed()),
    };
    let result: Result<serde_json::Value, BusinessError> = async move {
        let target = target(&state, &headers)?;
        require_origin(target, &headers, true)?;
        if headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_none_or(|value| !value.starts_with("application/json"))
        {
            return Err(malformed());
        }
        let (holding_id, command) = match path.as_slice() {
            [] => {
                let body: SetEnabledBody = json_body(&body)?;
                (
                    required_holding(&body.holding_id)?,
                    AiGatewayHttpCommand::SetEnabled(crate::gateway::domain_gateway::AiSetEnabledInput {
                        enabled: body.enabled,
                        expected_updated_at: body.expected_updated_at,
                        reason: body.reason,
                    }),
                )
            }
            [limits] if limits == "limits" => {
                let body: UpdateLimitsBody = json_body(&body)?;
                (
                    required_holding(&body.holding_id)?,
                    AiGatewayHttpCommand::UpdateLimits(crate::gateway::domain_gateway::AiPolicyChange {
                        enabled: body.enabled,
                        monthly_request_limit: body.monthly_request_limit,
                        monthly_spend_cap_satang: body.monthly_spend_cap_satang,
                        reservation_satang: body.reservation_satang,
                        reason: body.reason,
                    }),
                )
            }
            [statements] if statements == "statements" => {
                let body: StatementBody = json_body(&body)?;
                (
                    required_holding(&body.holding_id)?,
                    AiGatewayHttpCommand::RecordStatement(AiGatewayStatementInput {
                        id: statement_id(body.id)?,
                        provider: body.provider,
                        month: body.month,
                        currency: body.currency,
                        amount_minor: body.amount_minor,
                        statement_digest: body.statement_digest,
                    }),
                )
            }
            [cost] if cost == "cost-evidence" => {
                let body: CostBody = json_body(&body)?;
                thb_consistent(&body.currency, body.amount_minor, body.thb_satang)?;
                (
                    required_holding(&body.holding_id)?,
                    AiGatewayHttpCommand::RecordCost(AiGatewayCostInput {
                        request_id: statement_id(body.request_id)?,
                        provider_statement_id: statement_id(body.provider_statement_id)?,
                        currency: body.currency,
                        amount_minor: body.amount_minor,
                        thb_satang: body.thb_satang,
                        fx_evidence_ref: body.fx_evidence_ref,
                    }),
                )
            }
            [reconcile] if reconcile == "reconcile" => {
                let body: ReconcileBody = json_body(&body)?;
                (
                    required_holding(&body.holding_id)?,
                    AiGatewayHttpCommand::Reconcile(statement_id(body.statement_id)?),
                )
            }
            _ => return Err(missing()),
        };
        target
            .backend
            .command(AiGatewayHttpCommandRequest {
                host: &target.host,
                headers: &headers,
                holding_id,
                command,
            })
            .await
    }
    .await;
    respond(result, false)
}

pub fn ai_gateway_http_router(targets: Vec<AiGatewayHttpTarget>) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.host.chars().count() > 255
            || !valid_origin(&target.origin)
            || map.insert(target.host.clone(), target).is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/platform/billing/ai-gateway",
            get(read).post(command),
        )
        .route(
            "/api/v1/platform/billing/ai-gateway/{*path}",
            post(command_path),
        )
        .with_state(Arc::new(AiGatewayHttpState { targets: map })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thb_cost_must_match_amount_minor() {
        assert!(thb_consistent("THB", 100, 100).is_ok());
        assert_eq!(
            thb_consistent("THB", 100, 99).err().unwrap().code,
            "AI_GATEWAY_REQUEST_INVALID"
        );
        assert_eq!(
            thb_consistent("THB", 100, 101).err().unwrap().code,
            "AI_GATEWAY_REQUEST_INVALID"
        );
        assert!(thb_consistent("USD", 100, 3_500).is_ok());
    }

    #[test]
    fn token_and_fee_spoof_fields_are_rejected() {
        for field in [
            "inputTokens",
            "outputTokens",
            "serviceFee",
            "ratedChargeSatang",
            "markupPercent",
        ] {
            let body = format!(
                r#"{{"holdingId":"holding-1","requestId":"request-1","providerStatementId":"statement-1","currency":"THB","amountMinor":100,"thbSatang":100,"{field}":999}}"#
            );
            assert_eq!(
                json_body::<CostBody>(body.as_bytes()).err().unwrap().code,
                "AI_GATEWAY_REQUEST_INVALID"
            );
        }
        let body = r#"{"holdingId":"holding-1","id":"statement-1","provider":"provider-1","month":"2026-07","currency":"THB","amountMinor":100,"statementDigest":"digest","serviceFee":999}"#;
        assert_eq!(
            json_body::<StatementBody>(body.as_bytes())
                .err()
                .unwrap()
                .code,
            "AI_GATEWAY_REQUEST_INVALID"
        );
    }

    #[test]
    fn disable_only_rejects_limit_and_statement_fields() {
        for field in [
            "monthlyRequestLimit",
            "monthlySpendCapSatang",
            "reservationSatang",
            "id",
            "provider",
            "month",
            "currency",
            "amountMinor",
            "statementDigest",
        ] {
            let body = format!(
                r#"{{"holdingId":"holding-1","enabled":false,"expectedUpdatedAt":42,"reason":"incident","{field}":999}}"#
            );
            assert_eq!(
                json_body::<SetEnabledBody>(body.as_bytes()).err().unwrap().code,
                "AI_GATEWAY_REQUEST_INVALID",
                "{field}"
            );
        }
        let body = json_body::<SetEnabledBody>(
            br#"{"holdingId":"holding-1","enabled":false,"expectedUpdatedAt":42,"reason":"incident"}"#,
        )
        .unwrap();
        assert!(!body.enabled);
        assert_eq!(body.expected_updated_at, 42);
    }

    #[test]
    fn duplicate_json_keys_are_rejected() {
        for body in [
            r#"{"holdingId":"holding-1","enabled":true,"enabled":false,"expectedUpdatedAt":42,"reason":"x"}"#,
            r#"{"holdingId":"holding-1","holdingId":"holding-2","enabled":false,"expectedUpdatedAt":42,"reason":"x"}"#,
            r#"{"holdingId":"holding-1","enabled":false,"en\u0061bled":true,"expectedUpdatedAt":42,"reason":"x"}"#,
        ] {
            assert_eq!(
                json_body::<SetEnabledBody>(body.as_bytes()).err().unwrap().code,
                "AI_GATEWAY_REQUEST_INVALID",
                "{body}"
            );
        }
        assert!(json_body::<UpdateLimitsBody>(
            br#"{"holdingId":"holding-1","enabled":false,"monthlyRequestLimit":1,"monthlyRequestLimit":999999,"monthlySpendCapSatang":5000,"reservationSatang":500,"reason":"x"}"#
        )
        .is_err());
        assert!(json_body::<StatementBody>(
            br#"{"holdingId":"holding-1","id":"s-1","provider":"p","month":"2026-07","currency":"THB","amountMinor":1,"amountMinor":999,"statementDigest":"d"}"#
        )
        .is_err());
        assert!(dup_keys(br#"{"a":{"b":1,"b":2}}"#).is_err());
        assert!(dup_keys(br#"{"a":[{"b":1},{"b":2}]}"#).is_ok());
        assert!(dup_keys(br#"{"a":"{\"b\":1,\"b\":2}"}"#).is_ok());
        let body = json_body::<SetEnabledBody>(
            br#"{"holdingId":"holding-1","enabled":false,"expectedUpdatedAt":42,"reason":"a \"enabled\":true {\"enabled\":false}"}"#,
        )
        .unwrap();
        assert_eq!(body.reason, "a \"enabled\":true {\"enabled\":false}");
    }
}
