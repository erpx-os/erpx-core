//! Owner-local axum HTTP ingress for the native Agent AI-quota command.
//!
//! Transport facts only: exact registered Host/Holding target, exact browser
//! origin for mutations, one Idempotency-Key and a bounded JSON object. The
//! caller (composition) owns session/authority resolution, the serializable
//! Holding transaction and the `PgCompanyQuota` adapter. This router never
//! executes SQL and never mints an identity.
use crate::quota::domain_quota::{FundingSource, QuotaFinish, QuotaOutcome, QuotaReservation};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type AgentQuotaHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Typed write kind. Only the command side lives here (CQRS).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AgentQuotaHttpKind {
    Reserve(QuotaReservation),
    Finish(QuotaFinish),
}

impl AgentQuotaHttpKind {
    pub fn operation(&self) -> &'static str {
        match self {
            Self::Reserve(_) => "agent.ai_quota.reserve",
            Self::Finish(_) => "agent.ai_quota.finish",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AgentQuotaFinishScope {
    pub usage_id: String,
    pub holding_id: String,
    pub branch_id: Option<String>,
    pub connection_id: Option<String>,
    pub funding_source: FundingSource,
    pub feature: String,
}

pub struct AgentQuotaHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: AgentQuotaHttpKind,
    pub finish_scope: Option<AgentQuotaFinishScope>,
    pub key: Option<&'a CommandKey>,
}

#[derive(Clone, Debug)]
pub struct AgentQuotaHttpResponse {
    pub data: serde_json::Value,
}

impl AgentQuotaHttpResponse {
    pub fn value(self) -> serde_json::Value {
        self.data
    }
}

/// Composition-owned session/authority/transaction adapter.
pub trait AgentQuotaHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: AgentQuotaHttpRequest<'a>,
    ) -> AgentQuotaHttpFuture<'a, AgentQuotaHttpResponse>;
}

pub struct AgentQuotaHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub holding_id: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn AgentQuotaHttpBackend>,
}

struct AgentQuotaHttpState {
    targets: BTreeMap<(String, String), AgentQuotaHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "AI_QUOTA_REQUEST_INVALID",
        "Use one bounded AI quota command.",
    )
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "AI_QUOTA_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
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
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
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

fn bounded(body: serde_json::Value) -> Response {
    let mut response =
        (StatusCode::OK, Json(serde_json::json!({"data": body}))).into_response();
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

fn target<'a>(
    state: &'a AgentQuotaHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a AgentQuotaHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// Build the owner router bound to a backend. The lead mounts the result.
pub fn agent_quota_http_router(
    targets: Vec<AgentQuotaHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !bounded_id(&target.holding_id, 180)
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/agent/ai/quota",
            post(command),
        )
        .with_state(Arc::new(AgentQuotaHttpState {
            targets: configured,
        })))
}

fn mutation_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    unique_header(headers, KEY_HEADER)?
        .ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })
        .and_then(CommandKey::new)
}

fn bounded_id(value: &str, max: usize) -> bool {
    value.trim() == value
        && !value.trim().is_empty()
        && value.chars().count() <= max
        && !value.chars().any(char::is_control)
}

fn text<'a>(body: &'a serde_json::Value, field: &str) -> Result<&'a str, BusinessError> {
    body.get(field)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(malformed)
}

fn exact_integer(value: &serde_json::Value) -> Result<i64, BusinessError> {
    let value = value.as_i64().ok_or_else(malformed)?;
    if !(0..=MAX_SAFE_INTEGER).contains(&value) {
        return Err(malformed());
    }
    Ok(value)
}

fn integer(body: &serde_json::Value, field: &str) -> Result<i64, BusinessError> {
    exact_integer(body.get(field).ok_or_else(malformed)?)
}

fn optional_text<'a>(
    body: &'a serde_json::Value,
    field: &str,
) -> Result<Option<&'a str>, BusinessError> {
    match body.get(field) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(value) => value.as_str().map(Some).ok_or_else(malformed),
    }
}

fn fields(body: &serde_json::Value, allowed: &[&str]) -> Result<(), BusinessError> {
    let object = body.as_object().ok_or_else(malformed)?;
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(malformed());
    }
    Ok(())
}

#[cfg(test)]
fn parse_kind(body: &serde_json::Value) -> Result<AgentQuotaHttpKind, BusinessError> {
    Ok(parse_scoped(body)?.0)
}

fn parse_scoped(
    body: &serde_json::Value,
) -> Result<(AgentQuotaHttpKind, Option<AgentQuotaFinishScope>), BusinessError> {
    match text(body, "kind")? {
        "reserve" => {
            fields(
                body,
                &[
                    "kind",
                    "requestId",
                    "usageId",
                    "holdingId",
                    "companyId",
                    "branchId",
                    "connectionId",
                    "fundingSource",
                    "provider",
                    "model",
                    "feature",
                    "reservationSatang",
                    "monthlyRequestLimit",
                    "windowStart",
                    "windowEnd",
                    "now",
                ],
            )?;
            let reservation = QuotaReservation {
                request_id: text(body, "requestId")?.to_owned(),
                usage_id: text(body, "usageId")?.to_owned(),
                holding_id: text(body, "holdingId")?.to_owned(),
                company_id: text(body, "companyId")?.to_owned(),
                branch_id: optional_text(body, "branchId")?.map(str::to_owned),
                connection_id: optional_text(body, "connectionId")?.map(str::to_owned),
                funding_source: match text(body, "fundingSource")? {
                    "erpx" => crate::quota::domain_quota::FundingSource::Erpx,
                    "byok" => crate::quota::domain_quota::FundingSource::Byok,
                    "local" => crate::quota::domain_quota::FundingSource::Local,
                    _ => return Err(malformed()),
                },
                provider: text(body, "provider")?.to_owned(),
                model: text(body, "model")?.to_owned(),
                feature: text(body, "feature")?.to_owned(),
                reservation_satang: integer(body, "reservationSatang")?,
                monthly_request_limit: integer(body, "monthlyRequestLimit")?,
                window_start: integer(body, "windowStart")?,
                window_end: integer(body, "windowEnd")?,
                now: integer(body, "now")?,
            };
            reservation.validate().map_err(|_| malformed())?;
            if !(reservation.window_start <= reservation.now
                && reservation.now < reservation.window_end)
            {
                return Err(malformed());
            }
            Ok((AgentQuotaHttpKind::Reserve(reservation), None))
        }
        "finish" => {
            fields(
                body,
                &[
                    "kind",
                    "requestId",
                    "usageId",
                    "holdingId",
                    "companyId",
                    "branchId",
                    "connectionId",
                    "fundingSource",
                    "feature",
                    "outcome",
                    "inputTokens",
                    "outputTokens",
                    "units",
                    "now",
                ],
            )?;
            let usage_id = text(body, "usageId")?.to_owned();
            let holding_id = text(body, "holdingId")?.to_owned();
            let feature = text(body, "feature")?.to_owned();
            let branch_id = optional_text(body, "branchId")?.map(str::to_owned);
            let connection_id = optional_text(body, "connectionId")?.map(str::to_owned);
            if !bounded_id(&usage_id, 180)
                || !bounded_id(&holding_id, 180)
                || !bounded_id(&feature, 120)
                || branch_id
                    .as_deref()
                    .is_some_and(|value| !bounded_id(value, 180))
                || connection_id
                    .as_deref()
                    .is_some_and(|value| !bounded_id(value, 180))
            {
                return Err(malformed());
            }
            let funding_source = match text(body, "fundingSource")? {
                "erpx" => FundingSource::Erpx,
                "byok" => FundingSource::Byok,
                "local" => FundingSource::Local,
                _ => return Err(malformed()),
            };
            let outcome = match text(body, "outcome")? {
                "succeeded" => QuotaOutcome::Succeeded,
                "failed" => QuotaOutcome::Failed,
                _ => return Err(malformed()),
            };
            let map = match body.get("units") {
                Some(serde_json::Value::Object(map)) => map,
                _ => return Err(malformed()),
            };
            let mut units = BTreeMap::new();
            for (key, value) in map {
                let amount = exact_integer(value)?;
                if key.is_empty() || key.chars().count() > 80 || units.contains_key(key) {
                    return Err(malformed());
                }
                units.insert(key.clone(), amount);
            }
            let finish = QuotaFinish {
                request_id: text(body, "requestId")?.to_owned(),
                company_id: text(body, "companyId")?.to_owned(),
                outcome,
                input_tokens: integer(body, "inputTokens")?,
                output_tokens: integer(body, "outputTokens")?,
                units,
                now: integer(body, "now")?,
            };
            finish.validate().map_err(|_| malformed())?;
            Ok((
                AgentQuotaHttpKind::Finish(finish),
                Some(AgentQuotaFinishScope {
                    usage_id,
                    holding_id,
                    branch_id,
                    connection_id,
                    funding_source,
                    feature,
                }),
            ))
        }
        _ => Err(malformed()),
    }
}

struct StrictValue(serde_json::Value);

struct StrictVisitor;

impl<'de> serde::de::Visitor<'de> for StrictVisitor {
    type Value = StrictValue;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("one strict JSON value")
    }

    fn visit_bool<E: serde::de::Error>(self, value: bool) -> Result<Self::Value, E> {
        Ok(StrictValue(serde_json::Value::Bool(value)))
    }

    fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Self::Value, E> {
        Ok(StrictValue(serde_json::Value::Number(value.into())))
    }

    fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Self::Value, E> {
        Ok(StrictValue(serde_json::Value::Number(value.into())))
    }

    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Self::Value, E> {
        serde_json::Number::from_f64(value)
            .map(|number| StrictValue(serde_json::Value::Number(number)))
            .ok_or_else(|| <E as serde::de::Error>::custom("invalid number"))
    }

    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(StrictValue(serde_json::Value::String(value.to_owned())))
    }

    fn visit_string<E: serde::de::Error>(self, value: String) -> Result<Self::Value, E> {
        Ok(StrictValue(serde_json::Value::String(value)))
    }

    fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(StrictValue(serde_json::Value::Null))
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(StrictValue(serde_json::Value::Null))
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> Result<Self::Value, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = seq.next_element::<StrictValue>()? {
            values.push(value.0);
        }
        Ok(StrictValue(serde_json::Value::Array(values)))
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut object = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if object.contains_key(&key) {
                return Err(<A::Error as serde::de::Error>::custom("duplicate key"));
            }
            let value = map.next_value::<StrictValue>()?;
            object.insert(key, value.0);
        }
        Ok(StrictValue(serde_json::Value::Object(object)))
    }
}

impl<'de> serde::de::Deserialize<'de> for StrictValue {
    fn deserialize<D: serde::de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(StrictVisitor)
    }
}

fn strict_json(bytes: &[u8]) -> Result<serde_json::Value, BusinessError> {
    serde_json::from_slice::<StrictValue>(bytes)
        .map(|value| value.0)
        .map_err(|_| malformed())
}

async fn bounded_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    if request.uri().query().is_some() {
        return Err(malformed());
    }
    if request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_none_or(|value| !value.starts_with("application/json"))
    {
        return Err(malformed());
    }
    let body = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    let body = strict_json(&body)?;
    if !body.is_object() {
        return Err(malformed());
    }
    Ok(body)
}

async fn command(
    State(state): State<Arc<AgentQuotaHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let origin = unique_header(request.headers(), ORIGIN_HEADER)?.ok_or_else(forbidden)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        let key = mutation_key(request.headers())?;
        let headers = request.headers().clone();
        let body = bounded_body(request).await?;
        let (kind, finish_scope) = parse_scoped(&body)?;
        let body_holding_id = match (&kind, &finish_scope) {
            (AgentQuotaHttpKind::Reserve(reservation), _) => &reservation.holding_id,
            (AgentQuotaHttpKind::Finish(_), Some(scope)) => &scope.holding_id,
            (AgentQuotaHttpKind::Finish(_), None) => return Err(malformed()),
        };
        if body_holding_id != &target.holding_id {
            return Err(malformed());
        }
        target
            .backend
            .command(AgentQuotaHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind,
                finish_scope,
                key: Some(&key),
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Noop;
    impl AgentQuotaHttpBackend for Noop {
        fn command<'a>(
            &'a self,
            _: AgentQuotaHttpRequest<'a>,
        ) -> AgentQuotaHttpFuture<'a, AgentQuotaHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn configuration_requires_distinct_exact_holdings() {
        let backend = Arc::new(Noop);
        let target = || AgentQuotaHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            holding_id: "h-1".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(agent_quota_http_router(vec![target()]).is_ok());
        assert!(agent_quota_http_router(vec![target(), target()]).is_err());
        assert!(
            agent_quota_http_router(vec![AgentQuotaHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            agent_quota_http_router(vec![AgentQuotaHttpTarget {
                holding_id: " h-1".into(),
                ..target()
            }])
            .is_err()
        );
    }

    #[test]
    fn parses_bounded_reserve_and_finish_kinds() {
        let reserve = serde_json::json!({
            "kind":"reserve","requestId":"req-1","usageId":"use-1","holdingId":"h-1",
            "companyId":"c-1","branchId":null,"connectionId":null,"fundingSource":"erpx",
            "provider":"openai","model":"gpt","feature":"assistant","reservationSatang":0,
            "monthlyRequestLimit":100,"windowStart":1,"windowEnd":2,"now":1
        });
        assert!(matches!(
            parse_kind(&reserve).unwrap(),
            AgentQuotaHttpKind::Reserve(_)
        ));
        let finish = serde_json::json!({
            "kind":"finish","requestId":"req-1","usageId":"use-1","holdingId":"h-1",
            "companyId":"c-1","branchId":null,"connectionId":null,"fundingSource":"erpx",
            "feature":"assistant","outcome":"succeeded",
            "inputTokens":1,"outputTokens":2,"units":{"tokens":3},"now":1
        });
        assert!(matches!(
            parse_kind(&finish).unwrap(),
            AgentQuotaHttpKind::Finish(_)
        ));
        assert!(parse_kind(&serde_json::json!({"kind":"unknown"})).is_err());
    }

    #[test]
    fn rejects_stale_window_cost_and_dropped_units() {
        let reserve = |now: i64, window_start: i64, window_end: i64| {
            serde_json::json!({
                "kind":"reserve","requestId":"req-1","usageId":"use-1","holdingId":"h-1",
                "companyId":"c-1","branchId":null,"connectionId":null,"fundingSource":"erpx",
                "provider":"openai","model":"gpt","feature":"assistant","reservationSatang":100,
                "monthlyRequestLimit":100,"windowStart":window_start,"windowEnd":window_end,"now":now
            })
        };
        assert!(parse_kind(&reserve(1, 1, 2)).is_ok());
        assert!(parse_kind(&reserve(0, 1, 2)).is_err());
        assert!(parse_kind(&reserve(2, 1, 2)).is_err());
        assert!(parse_kind(&reserve(-1, 0, 2)).is_err());
        let mut stale_cost = reserve(1, 1, 2);
        stale_cost["reservationSatang"] = serde_json::json!(200);
        stale_cost["model"] = serde_json::json!("gpt-2");
        assert!(parse_kind(&stale_cost).is_ok());
        let mut extra = reserve(1, 1, 2);
        extra["outcome"] = serde_json::json!("succeeded");
        assert!(parse_kind(&extra).is_err());
        let finish = |units: serde_json::Value| {
            serde_json::json!({
                "kind":"finish","requestId":"req-1","usageId":"use-1","holdingId":"h-1",
                "companyId":"c-1","branchId":null,"connectionId":null,"fundingSource":"erpx",
                "feature":"assistant","outcome":"succeeded","inputTokens":1,"outputTokens":2,
                "units":units,"now":1
            })
        };
        assert!(parse_kind(&finish(serde_json::json!({"tokens":3}))).is_ok());
        assert!(parse_kind(&finish(serde_json::json!(3))).is_err());
        assert!(parse_kind(&finish(serde_json::json!("3"))).is_err());
        let mut missing = finish(serde_json::json!({}));
        missing.as_object_mut().unwrap().remove("units");
        assert!(parse_kind(&missing).is_err());
        let mut stale = finish(serde_json::json!({}));
        stale["model"] = serde_json::json!("gpt-2");
        stale["reservationSatang"] = serde_json::json!(200);
        assert!(parse_kind(&stale).is_err());
        for (field, value) in [
            ("fundingSource", serde_json::json!("bogus")),
            ("usageId", serde_json::json!(123)),
            ("usageId", serde_json::json!("")),
            ("usageId", serde_json::json!(" use-1")),
            ("holdingId", serde_json::json!({})),
            ("feature", serde_json::json!(123)),
            ("branchId", serde_json::json!(123)),
            ("branchId", serde_json::json!("")),
            ("connectionId", serde_json::json!({})),
        ] {
            let mut bad = finish(serde_json::json!({"tokens":3}));
            bad[field] = value;
            assert!(parse_kind(&bad).is_err());
        }
        let mut missing_scope = finish(serde_json::json!({"tokens":3}));
        missing_scope.as_object_mut().unwrap().remove("usageId");
        assert!(parse_kind(&missing_scope).is_err());
    }

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }
    impl AgentQuotaHttpBackend for Probe {
        fn command<'a>(
            &'a self,
            request: AgentQuotaHttpRequest<'a>,
        ) -> AgentQuotaHttpFuture<'a, AgentQuotaHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}",
                    request.key.map(CommandKey::as_str).unwrap_or("-"),
                    request.kind.operation(),
                    request
                        .finish_scope
                        .as_ref()
                        .map_or("-", |scope| scope.holding_id.as_str())
                ));
                Ok(AgentQuotaHttpResponse {
                    data: serde_json::json!({"status":"reserved"}),
                })
            })
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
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
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    #[tokio::test]
    async fn actual_router_retains_target_origin_key_and_maps_errors() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = agent_quota_http_router(vec![AgentQuotaHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            holding_id: "h-1".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe { seen: seen.clone() }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let body = r#"{"kind":"finish","requestId":"req-1","usageId":"use-1","holdingId":"h-1","companyId":"c-1","branchId":null,"connectionId":null,"fundingSource":"erpx","feature":"assistant","outcome":"succeeded","inputTokens":1,"outputTokens":2,"units":{},"now":1}"#;
        let response = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/agent/ai/quota HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: quota-key-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(response.0, 200);
        assert_eq!(response.1["data"]["status"], "reserved");
        assert_eq!(response.1["status"], serde_json::Value::Null);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["quota-key-1:agent.ai_quota.finish:h-1".to_owned()]
        );
        let forbidden = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/agent/ai/quota HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nIdempotency-Key: quota-key-2\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(forbidden.0, 403);
        let untyped = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/agent/ai/quota HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: quota-key-3\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(untyped.0, 422);
        let mismatched_finish = body.replace("\"holdingId\":\"h-1\"", "\"holdingId\":\"h-2\"");
        let wrong_finish = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/agent/ai/quota HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: quota-key-4\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{mismatched_finish}",
                mismatched_finish.len()
            ),
        )
        .await;
        assert_eq!(wrong_finish.0, 422);
        let reserve_body = r#"{"kind":"reserve","requestId":"req-1","usageId":"use-1","holdingId":"h-2","companyId":"c-1","branchId":null,"connectionId":null,"fundingSource":"erpx","provider":"openai","model":"gpt","feature":"assistant","reservationSatang":0,"monthlyRequestLimit":100,"windowStart":0,"windowEnd":2,"now":1}"#;
        let wrong_reserve = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/agent/ai/quota HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: quota-key-5\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reserve_body}",
                reserve_body.len()
            ),
        )
        .await;
        assert_eq!(wrong_reserve.0, 422);
        assert_eq!(seen.lock().unwrap().len(), 1);
        let _ = server.abort();
    }

    #[test]
    fn exact_decimal_bounds_and_duplicate_keys_are_rejected() {
        let reserve = |window_end: i64| {
            serde_json::json!({
                "kind":"reserve","requestId":"req-1","usageId":"use-1","holdingId":"h-1",
                "companyId":"c-1","branchId":null,"connectionId":null,"fundingSource":"erpx",
                "provider":"openai","model":"gpt","feature":"assistant","reservationSatang":0,
                "monthlyRequestLimit":100,"windowStart":0,"windowEnd":window_end,"now":1
            })
        };
        assert!(parse_kind(&reserve(MAX_SAFE_INTEGER)).is_ok());
        assert!(parse_kind(&reserve(MAX_SAFE_INTEGER + 1)).is_err());
        let finish = serde_json::json!({
            "kind":"finish","requestId":"req-1","usageId":"use-1","holdingId":"h-1",
            "companyId":"c-1","branchId":null,"connectionId":null,"fundingSource":"erpx",
            "feature":"assistant","outcome":"succeeded","inputTokens":1,"outputTokens":2,
            "units":{"tokens":3},"now":1
        });
        let mut fractional = finish.clone();
        fractional["inputTokens"] = serde_json::json!(1.5);
        assert!(parse_kind(&fractional).is_err());
        let mut unsafe_now = finish.clone();
        unsafe_now["now"] = serde_json::json!(MAX_SAFE_INTEGER + 1);
        assert!(parse_kind(&unsafe_now).is_err());
        let mut unsafe_units = finish.clone();
        unsafe_units["units"] = serde_json::json!({"tokens": MAX_SAFE_INTEGER + 1});
        assert!(parse_kind(&unsafe_units).is_err());
        assert!(strict_json(br#"{"companyId":"c-1","companyId":"c-2"}"#).is_err());
        assert!(strict_json(br#"{"companyId":"c-1","comp\u0061nyId":"c-2"}"#).is_err());
        assert!(strict_json(br#"{"units":{"tokens":1,"tokens":2}}"#).is_err());
        assert!(strict_json(br#"{"units":{"tokens":1}}"#).is_ok());
        assert!(strict_json(b"{} {}").is_err());
    }

    #[test]
    fn finish_scope_reaches_the_backend_request() {
        let finish = serde_json::json!({
            "kind":"finish","requestId":"req-1","usageId":"use-1","holdingId":"h-1",
            "companyId":"c-1","branchId":null,"connectionId":null,"fundingSource":"byok",
            "feature":"assistant","outcome":"failed","inputTokens":1,"outputTokens":2,
            "units":{"tokens":3},"now":1
        });
        let (kind, scope) = parse_scoped(&finish).unwrap();
        assert!(matches!(kind, AgentQuotaHttpKind::Finish(_)));
        let scope = scope.unwrap();
        assert_eq!(scope.usage_id, "use-1");
        assert_eq!(scope.holding_id, "h-1");
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.connection_id, None);
        assert_eq!(scope.funding_source, FundingSource::Byok);
        assert_eq!(scope.feature, "assistant");
        let reserve = serde_json::json!({
            "kind":"reserve","requestId":"req-1","usageId":"use-1","holdingId":"h-1",
            "companyId":"c-1","branchId":null,"connectionId":null,"fundingSource":"erpx",
            "provider":"openai","model":"gpt","feature":"assistant","reservationSatang":0,
            "monthlyRequestLimit":100,"windowStart":0,"windowEnd":2,"now":1
        });
        assert!(parse_scoped(&reserve).unwrap().1.is_none());
    }
}
