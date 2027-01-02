//! Native Talent exact-path command dispatcher.
//!
//! Transport facts only: a registered Host/Holding target, the exact browser
//! path `POST /api/v1/holdings/{holding_slug}/talent`, one strict JSON command
//! whose `entity` discriminator selects the owning subresource backend, and
//! business-error mapping. This is the native replacement for the retained
//! TypeScript singular route: it reads the same browser body contract
//! (`entity`, optional `id`, plus the command fields), checks Origin and
//! Idempotency-Key exactly as that route did, validates the
//! candidate-privacy and requisition bodies exactly as the retained
//! transports did, strips `entity`/`id`, and forwards the remaining body to
//! the same backend trait objects the subresource routers use
//! ([`TalentRequisitionHttpBackend`], [`TalentLifecycleHttpBackend`]). Session
//! resolution, scope, purchase admission and the owner unit stay composition
//! responsibilities behind those backends; no SQL lives here.
//!
//! Fail-closed entity handling matches the retained route: an unregistered
//! or missing `entity`, and a candidate change (no such subresource), return
//! 422 `TALENT_ENTITY_REQUIRED`. A router built with no targets reproduces
//! the route's 503 unavailable branches instead; a target registers only
//! with both backends present.
use crate::requisition::adapters_requisition_http::{
    TalentRequisitionHttpBackend, TalentRequisitionHttpCommand, TalentRequisitionHttpRequest,
    TalentRequisitionHttpResponse,
};
use crate::talent_http::adapters_talent_http::{
    TalentLifecycleHttpBackend, TalentLifecycleHttpCommand, TalentLifecycleHttpRequest,
};
use crate::candidate::domain_candidate::{candidate_not_found, request_invalid};
use crate::offer::domain_offer::offer_not_found;
use crate::requisition::domain_requisition::{chars_len, js_trim, requisition_not_found, valid_date};
use crate::talent_application::domain_talent_application::{application_not_found, proposal_not_found};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

const BODY_LIMIT: usize = 16 * 1024;
const ORIGIN_HEADER_NAME: &str = "origin";
const KEY_HEADER_NAME: &str = "idempotency-key";
const REQUISITION_CHANGE_ACTIONS: [&str; 5] = ["approve", "reject", "open", "close", "cancel"];
const PRIVACY_ACTIONS: [&str; 4] = ["hold", "release", "withdraw", "erase"];

pub struct TalentDispatcherHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub requisition_backend: Arc<dyn TalentRequisitionHttpBackend>,
    pub lifecycle_backend: Arc<dyn TalentLifecycleHttpBackend>,
}

struct TalentDispatcherHttpState {
    targets: BTreeMap<(String, String), TalentDispatcherHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    request_invalid()
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "TALENT_DISPATCHER_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn entity_required() -> BusinessError {
    BusinessError::invalid(
        "TALENT_ENTITY_REQUIRED",
        "Choose a registered Recruitment record type.",
    )
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}
fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}
fn requisition_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("TALENT_REQUISITION_INVALID", message)
}
fn validation_failed(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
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
fn valid_id(value: &str) -> bool {
    RecordId::new(value.to_owned()).is_ok()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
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
fn bounded(body: Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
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
    state: &'a TalentDispatcherHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a TalentDispatcherHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    // Retained-route Origin semantics: an absent Origin is allowed; a
    // present Origin must equal the registered Holding origin exactly.
    let origin_name = HeaderName::from_static(ORIGIN_HEADER_NAME);
    if unique_header(headers, origin_name)?.is_some_and(|value| value != target.origin) {
        return Err(origin_forbidden());
    }
    Ok(target)
}
fn ensure_no_query(request: &Request) -> Result<(), BusinessError> {
    match request.uri().query() {
        None | Some("") => Ok(()),
        Some(_) => Err(malformed()),
    }
}
async fn strict_body(request: Request) -> Result<Value, BusinessError> {
    let content_type =
        unique_header(request.headers(), header::CONTENT_TYPE)?.ok_or_else(malformed)?;
    if content_type.split(';').next().map(str::trim) != Some("application/json") {
        return Err(malformed());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        return Err(malformed());
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
    if !value.is_object() {
        return Err(malformed());
    }
    Ok(value)
}
fn strict_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let name = HeaderName::from_static(KEY_HEADER_NAME);
    let value = unique_header(headers, name)?.ok_or_else(|| {
        BusinessError::invalid(
            "COMMAND_KEY_REQUIRED",
            "Idempotency-Key is required for this Talent command.",
        )
    })?;
    CommandKey::new(value.to_owned())?;
    Ok(value.to_owned())
}
fn as_integral(value: Option<&Value>) -> Option<i64> {
    let number = value?.as_number()?;
    if let Some(integer) = number.as_i64() {
        return Some(integer);
    }
    if let Some(unsigned) = number.as_u64() {
        return i64::try_from(unsigned).ok();
    }
    let float = number.as_f64()?;
    if float.fract() == 0.0 && float >= i64::MIN as f64 && float <= i64::MAX as f64 {
        Some(float as i64)
    } else {
        None
    }
}
fn text_within(value: Option<&Value>, minimum: usize, maximum: usize) -> bool {
    value.is_some_and(|item| {
        item.as_str()
            .is_some_and(|text| (minimum..=maximum).contains(&chars_len(text)))
    })
}
fn stripped_body(body: &Value) -> Value {
    let mut object = body.as_object().cloned().unwrap_or_default();
    object.remove("entity");
    object.remove("id");
    Value::Object(object)
}

pub fn talent_dispatcher_http_router(
    targets: Vec<TalentDispatcherHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/talent",
            post(exact_talent_command),
        )
        .with_state(Arc::new(TalentDispatcherHttpState {
            targets: configured,
        })))
}

fn respond_lifecycle(
    result: Result<crate::talent_http::adapters_talent_http::TalentLifecycleHttpResponse, BusinessError>,
) -> Response {
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}
fn respond_requisition(result: Result<TalentRequisitionHttpResponse, BusinessError>) -> Response {
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn unconfigured_command(headers: &HeaderMap, request: Request) -> Response {
    let host = match unique_header(headers, header::HOST) {
        Ok(Some(value)) if !value.is_empty() => value.to_owned(),
        Ok(_) => return error_response(missing()),
        Err(error) => return error_response(error),
    };
    let origin_name = HeaderName::from_static(ORIGIN_HEADER_NAME);
    match unique_header(headers, origin_name) {
        Ok(Some(value)) if value != format!("https://{host}") => {
            return error_response(origin_forbidden())
        }
        Ok(_) => {}
        Err(error) => return error_response(error),
    }
    if let Err(error) = ensure_no_query(&request) {
        return error_response(error);
    }
    if let Err(error) = strict_key(headers) {
        return error_response(error);
    }
    let body = match strict_body(request).await {
        Ok(body) => body,
        Err(error) => return error_response(error),
    };
    let entity = body.get("entity").and_then(Value::as_str).unwrap_or("");
    let has_id = body.get("id").and_then(Value::as_str).is_some();
    match entity {
        "candidate-privacy" => match privacy_request(&body) {
            Ok(_) => error_response(unavailable(
                "NATIVE_TALENT_UNAVAILABLE",
                "The native Talent service is unavailable.",
            )),
            Err(error) => error_response(error),
        },
        _ if has_id && matches!(entity, "requisition" | "application" | "proposal" | "offer") => {
            error_response(unavailable(
                "NATIVE_TALENT_LIFECYCLE_UNAVAILABLE",
                "The native Talent lifecycle command is unavailable.",
            ))
        }
        _ if has_id => error_response(entity_required()),
        "requisition" => error_response(unavailable(
            "NATIVE_TALENT_REQUISITION_UNAVAILABLE",
            "The native Talent requisition command is unavailable.",
        )),
        "candidate" | "application" | "proposal" | "offer" => {
            error_response(unavailable(
                "NATIVE_TALENT_LIFECYCLE_UNAVAILABLE",
                "The native Talent lifecycle command is unavailable.",
            ))
        }
        _ => error_response(entity_required()),
    }
}

async fn exact_talent_command(
    State(state): State<Arc<TalentDispatcherHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    if state.targets.is_empty() {
        return unconfigured_command(&headers, request).await;
    }
    let target = match target(&state, &headers, &slug) {
        Ok(target) => target,
        Err(error) => return error_response(error),
    };
    if let Err(error) = ensure_no_query(&request) {
        return error_response(error);
    }
    let key = match strict_key(&headers) {
        Ok(key) => key,
        Err(error) => return error_response(error),
    };
    let body = match strict_body(request).await {
        Ok(body) => body,
        Err(error) => return error_response(error),
    };
    let entity = body.get("entity").and_then(Value::as_str).unwrap_or("");
    match entity {
        "candidate-privacy" => dispatch_candidate_privacy(target, &headers, &body, &key).await,
        "requisition" => dispatch_requisition(target, &headers, &body, &key).await,
        "candidate" | "application" | "proposal" | "offer" => {
            dispatch_lifecycle(target, &headers, &body, &key, entity).await
        }
        _ => error_response(entity_required()),
    }
}

fn privacy_request(body: &Value) -> Result<(String, Value), BusinessError> {
    let object = body.as_object().cloned().unwrap_or_default();
    let keys_exact = object.len() == 5
        && ["entity", "id", "action", "expectedVersion", "reason"]
            .iter()
            .all(|name| object.contains_key(*name));
    let id = body.get("id").and_then(Value::as_str).unwrap_or("");
    let action = body.get("action").and_then(Value::as_str).unwrap_or("");
    let expected_version = as_integral(body.get("expectedVersion"));
    let reason_ok = body
        .get("reason")
        .and_then(Value::as_str)
        .is_some_and(|reason| {
            let trimmed = chars_len(js_trim(reason));
            (8..=2000).contains(&trimmed)
        });
    if !keys_exact || id.is_empty() {
        return Err(validation_failed("Review the candidate privacy request."));
    }
    if !PRIVACY_ACTIONS.contains(&action) {
        return Err(validation_failed(
            "Choose a registered candidate privacy action.",
        ));
    }
    if !expected_version.is_some_and(|value| value > 0) || !reason_ok {
        return Err(validation_failed("Review the candidate privacy request."));
    }
    if !valid_id(id) {
        return Err(candidate_not_found());
    }
    Ok((
        id.to_owned(),
        serde_json::json!({
            "action": body.get("action").cloned().unwrap_or(Value::Null),
            "expectedVersion": body.get("expectedVersion").cloned().unwrap_or(Value::Null),
            "reason": body.get("reason").cloned().unwrap_or(Value::Null),
        }),
    ))
}

async fn dispatch_candidate_privacy(
    target: &TalentDispatcherHttpTarget,
    headers: &HeaderMap,
    body: &Value,
    key: &str,
) -> Response {
    // Retained-route Zod contract, strict: exactly entity/id/action/
    // expectedVersion/reason, action in the privacy enum, expectedVersion a
    // positive integer, reason 8..=2000 after trim. Failures keep the
    // route's 422 VALIDATION_FAILED code; the backend re-validates.
    let (id, forwarded) = match privacy_request(body) {
        Ok(pair) => pair,
        Err(error) => return error_response(error),
    };
    respond_lifecycle(
        target
            .lifecycle_backend
            .execute(TalentLifecycleHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers,
                command: TalentLifecycleHttpCommand::CandidatePrivacyChange {
                    candidate_id: id.to_owned(),
                    body: forwarded,
                    idempotency_key: key.to_owned(),
                },
            })
            .await,
    )
}

async fn dispatch_requisition(
    target: &TalentDispatcherHttpTarget,
    headers: &HeaderMap,
    body: &Value,
    key: &str,
) -> Response {
    // Retained transport semantics: a non-string id counts as absent; any
    // string id (even empty) selects the change branch.
    let id = body.get("id").and_then(Value::as_str);
    let action = body.get("action").and_then(Value::as_str);
    match id {
        None => {
            if action.is_some() {
                return error_response(requisition_invalid(
                    "A new requisition does not accept a transition action.",
                ));
            }
            let openings = as_integral(body.get("openings"));
            let valid_create = text_within(body.get("jobTitle"), 2, 160)
                && openings.is_some_and(|value| (1..=1000).contains(&value))
                && body
                    .get("targetStartDate")
                    .and_then(Value::as_str)
                    .is_some_and(valid_date)
                && text_within(body.get("description"), 3, 3000);
            if !valid_create {
                return error_response(requisition_invalid(
                    "Review the requisition details and try again.",
                ));
            }
            let forwarded = serde_json::json!({
                "jobTitle": body.get("jobTitle").cloned().unwrap_or(Value::Null),
                "openings": body.get("openings").cloned().unwrap_or(Value::Null),
                "targetStartDate": body.get("targetStartDate").cloned().unwrap_or(Value::Null),
                "description": body.get("description").cloned().unwrap_or(Value::Null),
            });
            respond_requisition(
                target
                    .requisition_backend
                    .execute(TalentRequisitionHttpRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers,
                        command: TalentRequisitionHttpCommand::Create {
                            body: forwarded,
                            idempotency_key: key.to_owned(),
                        },
                    })
                    .await,
            )
        }
        Some(id) => {
            let valid_action =
                action.is_some_and(|value| REQUISITION_CHANGE_ACTIONS.contains(&value));
            if !valid_action {
                return error_response(requisition_invalid(
                    "Choose a registered requisition transition.",
                ));
            }
            let expected_ok =
                as_integral(body.get("expectedVersion")).is_some_and(|value| value >= 1);
            if !expected_ok || !text_within(body.get("reason"), 3, 3000) {
                return error_response(requisition_invalid(
                    "Review the requisition change and try again.",
                ));
            }
            if !valid_id(id) {
                return error_response(requisition_not_found());
            }
            let forwarded = serde_json::json!({
                "action": body.get("action").cloned().unwrap_or(Value::Null),
                "expectedVersion": body.get("expectedVersion").cloned().unwrap_or(Value::Null),
                "reason": body.get("reason").cloned().unwrap_or(Value::Null),
            });
            respond_requisition(
                target
                    .requisition_backend
                    .execute(TalentRequisitionHttpRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers,
                        command: TalentRequisitionHttpCommand::Change {
                            requisition_id: id.to_owned(),
                            body: forwarded,
                            idempotency_key: key.to_owned(),
                        },
                    })
                    .await,
            )
        }
    }
}

async fn dispatch_lifecycle(
    target: &TalentDispatcherHttpTarget,
    headers: &HeaderMap,
    body: &Value,
    key: &str,
    entity: &str,
) -> Response {
    // Retained lifecycle semantics: only a non-empty string id selects the
    // change branch; entity/id are stripped before forwarding.
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    let forwarded = stripped_body(body);
    let command = match (entity, id) {
        ("candidate", None) => TalentLifecycleHttpCommand::CandidateCreate {
            body: forwarded,
            idempotency_key: key.to_owned(),
        },
        ("candidate", Some(_)) => return error_response(entity_required()),
        ("application", None) => TalentLifecycleHttpCommand::ApplicationCreate {
            body: forwarded,
            idempotency_key: key.to_owned(),
        },
        ("application", Some(id)) => {
            if !valid_id(id) {
                return error_response(application_not_found());
            }
            TalentLifecycleHttpCommand::ApplicationChange {
                application_id: id.to_owned(),
                body: forwarded,
                idempotency_key: key.to_owned(),
            }
        }
        ("proposal", None) => TalentLifecycleHttpCommand::ProposalCreate {
            body: forwarded,
            idempotency_key: key.to_owned(),
        },
        ("proposal", Some(id)) => {
            if !valid_id(id) {
                return error_response(proposal_not_found());
            }
            TalentLifecycleHttpCommand::ProposalChange {
                proposal_id: id.to_owned(),
                body: forwarded,
                idempotency_key: key.to_owned(),
            }
        }
        ("offer", None) => TalentLifecycleHttpCommand::OfferCreate {
            body: forwarded,
            idempotency_key: key.to_owned(),
        },
        ("offer", Some(id)) => {
            if !valid_id(id) {
                return error_response(offer_not_found());
            }
            TalentLifecycleHttpCommand::OfferChange {
                offer_id: id.to_owned(),
                body: forwarded,
                idempotency_key: key.to_owned(),
            }
        }
        _ => return error_response(entity_required()),
    };
    respond_lifecycle(
        target
            .lifecycle_backend
            .execute(TalentLifecycleHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers,
                command,
            })
            .await,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::requisition::adapters_requisition_http::{
        TalentRequisitionHttpFuture, TalentRequisitionHttpRequest, TalentRequisitionHttpResponse,
    };
    use crate::talent_http::adapters_talent_http::{
        TalentLifecycleHttpFuture, TalentLifecycleHttpRequest, TalentLifecycleHttpResponse,
    };
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }

    fn marker(body: &Value) -> &'static str {
        if body.get("entity").is_some() || body.get("id").is_some() {
            "|leaked"
        } else {
            ""
        }
    }

    impl TalentRequisitionHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: TalentRequisitionHttpRequest<'a>,
        ) -> TalentRequisitionHttpFuture<'a, TalentRequisitionHttpResponse> {
            Box::pin(async move {
                let seen = match &request.command {
                    TalentRequisitionHttpCommand::Create {
                        body,
                        idempotency_key,
                    } => format!(
                        "req-create|{idempotency_key}|{}|{}|keys{}",
                        body["jobTitle"].as_str().unwrap_or(""),
                        body["openings"].as_i64().unwrap_or(-1),
                        marker(body)
                    ),
                    TalentRequisitionHttpCommand::Change {
                        requisition_id,
                        body,
                        idempotency_key,
                    } => format!(
                        "req-change|{requisition_id}|{idempotency_key}|{}|keys{}",
                        body["action"].as_str().unwrap_or(""),
                        marker(body)
                    ),
                    _ => "req-other".to_owned(),
                };
                self.seen.lock().unwrap().push(seen);
                Ok(TalentRequisitionHttpResponse {
                    data: serde_json::json!({"id": "talent-req-1", "version": 1}),
                    context: serde_json::json!({"userId": "user"}),
                })
            })
        }
    }

    impl TalentLifecycleHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: TalentLifecycleHttpRequest<'a>,
        ) -> TalentLifecycleHttpFuture<'a, TalentLifecycleHttpResponse> {
            Box::pin(async move {
                let seen = match &request.command {
                    TalentLifecycleHttpCommand::CandidateCreate {
                        body,
                        idempotency_key,
                    } => format!(
                        "candidate-create|{idempotency_key}|{}|keys{}",
                        body["legalName"].as_str().unwrap_or(""),
                        marker(body)
                    ),
                    TalentLifecycleHttpCommand::CandidatePrivacyChange {
                        candidate_id,
                        body,
                        idempotency_key,
                    } => format!(
                        "privacy-change|{candidate_id}|{idempotency_key}|{}|keys{}",
                        body["action"].as_str().unwrap_or(""),
                        marker(body)
                    ),
                    TalentLifecycleHttpCommand::ApplicationCreate {
                        body,
                        idempotency_key,
                    } => format!(
                        "application-create|{idempotency_key}|{}|keys{}",
                        body["requisitionId"].as_str().unwrap_or(""),
                        marker(body)
                    ),
                    TalentLifecycleHttpCommand::ApplicationChange {
                        application_id,
                        body,
                        idempotency_key,
                    } => format!(
                        "application-change|{application_id}|{idempotency_key}|{}|keys{}",
                        body["action"].as_str().unwrap_or(""),
                        marker(body)
                    ),
                    TalentLifecycleHttpCommand::ProposalCreate {
                        body,
                        idempotency_key,
                    } => format!(
                        "proposal-create|{idempotency_key}|{}|keys{}",
                        body["applicationId"].as_str().unwrap_or(""),
                        marker(body)
                    ),
                    TalentLifecycleHttpCommand::ProposalChange {
                        proposal_id,
                        body,
                        idempotency_key,
                    } => format!(
                        "proposal-change|{proposal_id}|{idempotency_key}|{}|keys{}",
                        body["action"].as_str().unwrap_or(""),
                        marker(body)
                    ),
                    TalentLifecycleHttpCommand::OfferCreate {
                        body,
                        idempotency_key,
                    } => format!(
                        "offer-create|{idempotency_key}|{}|keys{}",
                        body["baseAmount"].as_str().unwrap_or(""),
                        marker(body)
                    ),
                    TalentLifecycleHttpCommand::OfferChange {
                        offer_id,
                        body,
                        idempotency_key,
                    } => format!(
                        "offer-change|{offer_id}|{idempotency_key}|{}|keys{}",
                        body["action"].as_str().unwrap_or(""),
                        marker(body)
                    ),
                    _ => "lifecycle-other".to_owned(),
                };
                self.seen.lock().unwrap().push(seen);
                Ok(TalentLifecycleHttpResponse {
                    data: serde_json::json!({"id": "talent-1", "version": 2}),
                    context: serde_json::json!({"userId": "user"}),
                })
            })
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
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
            text,
        )
    }

    fn post(path: &str, host: &str, origin: Option<&str>, key: Option<&str>, body: &str) -> String {
        let origin = origin
            .map(|value| format!("Origin: {value}\r\n"))
            .unwrap_or_default();
        let key = key
            .map(|value| format!("Idempotency-Key: {value}\r\n"))
            .unwrap_or_default();
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Content-Type: application/json\r\n{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn target(seen: Arc<Mutex<Vec<String>>>) -> TalentDispatcherHttpTarget {
        let probe = Arc::new(Probe { seen });
        TalentDispatcherHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            requisition_backend: probe.clone(),
            lifecycle_backend: probe,
        }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let make = || target(seen.clone());
        assert!(talent_dispatcher_http_router(vec![make()]).is_ok());
        assert!(talent_dispatcher_http_router(vec![make(), make()]).is_err());
        let bad_origin = TalentDispatcherHttpTarget {
            origin: "http://acme.example.test".into(),
            ..make()
        };
        assert!(talent_dispatcher_http_router(vec![bad_origin]).is_err());
        let bad_slug = TalentDispatcherHttpTarget {
            holding_slug: "ACME".into(),
            ..make()
        };
        assert!(talent_dispatcher_http_router(vec![bad_slug]).is_err());
    }

    #[tokio::test]
    async fn exact_router_dispatches_every_retained_kind() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = talent_dispatcher_http_router(vec![target(seen.clone())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let path = "/api/v1/holdings/acme/talent";
        let host = "acme.example.test";
        let origin = Some("https://acme.example.test");

        let cases: [(&str, &str, &str); 10] = [
            (
                r#"{"entity":"requisition","jobTitle":"Service specialist","openings":2,"targetStartDate":"2026-11-01","description":"Serve customer cases."}"#,
                "talent-req-command-1",
                "req-create|talent-req-command-1|Service specialist|2|keys",
            ),
            (
                r#"{"entity":"requisition","id":"talent-req-1","action":"approve","expectedVersion":1,"reason":"Independent review"}"#,
                "talent-req-command-2",
                "req-change|talent-req-1|talent-req-command-2|approve|keys",
            ),
            (
                r#"{"entity":"candidate","legalName":"Anong Candidate","email":"anong@example.test","consentEvidence":"Signed consent","retentionUntil":"2027-01-01"}"#,
                "talent-candidate-command-1",
                "candidate-create|talent-candidate-command-1|Anong Candidate|keys",
            ),
            (
                r#"{"entity":"candidate-privacy","id":"talent-candidate-1","action":"hold","expectedVersion":1,"reason":"Independent privacy review"}"#,
                "talent-privacy-command-1",
                "privacy-change|talent-candidate-1|talent-privacy-command-1|hold|keys",
            ),
            (
                r#"{"entity":"application","requisitionId":"talent-req-1","requisitionVersion":2,"candidateId":"talent-candidate-1","ownerId":"owner"}"#,
                "talent-application-command-1",
                "application-create|talent-application-command-1|talent-req-1|keys",
            ),
            (
                r#"{"entity":"application","id":"talent-application-1","action":"interview","expectedVersion":1,"reason":"Schedule the interview"}"#,
                "talent-application-command-2",
                "application-change|talent-application-1|talent-application-command-2|interview|keys",
            ),
            (
                r#"{"entity":"proposal","applicationId":"talent-application-1","applicationVersion":1,"recommendation":"hire","scoreBps":8750,"evidence":"Strong interview evidence"}"#,
                "talent-proposal-command-1",
                "proposal-create|talent-proposal-command-1|talent-application-1|keys",
            ),
            (
                r#"{"entity":"proposal","id":"talent-proposal-1","action":"accept","expectedVersion":1,"reason":"Panel recommends hire"}"#,
                "talent-proposal-command-3",
                "proposal-change|talent-proposal-1|talent-proposal-command-3|accept|keys",
            ),
            (
                r#"{"entity":"offer","applicationId":"talent-application-1","applicationVersion":3,"currency":"THB","baseAmount":"45000.50","startDate":"2026-12-01","expiresOn":"2026-11-25","terms":"Twelve-month contract"}"#,
                "talent-offer-command-1",
                "offer-create|talent-offer-command-1|45000.50|keys",
            ),
            (
                r#"{"entity":"offer","id":"talent-offer-1","action":"approve-offer","expectedVersion":1,"reason":"Independent approval"}"#,
                "talent-offer-command-2",
                "offer-change|talent-offer-1|talent-offer-command-2|approve-offer|keys",
            ),
        ];
        for (body, key, expected) in cases {
            let (status, reply, headers) =
                http(addr, post(path, host, origin, Some(key), body)).await;
            assert_eq!(status, 200, "{expected}");
            let want_data = if expected.starts_with("req-") {
                serde_json::json!({"id": "talent-req-1", "version": 1})
            } else {
                serde_json::json!({"id": "talent-1", "version": 2})
            };
            assert_eq!(reply["data"], want_data, "{expected}");
            assert_eq!(
                reply["context"],
                serde_json::json!({"userId": "user"}),
                "{expected}"
            );
            assert!(
                headers.contains("cache-control: private, no-store"),
                "{expected}"
            );
            assert_eq!(seen.lock().unwrap().last().cloned().unwrap(), expected);
        }

        // Empty-string lifecycle id still selects create (retained quirk).
        let (status, _, _) = http(
            addr,
            post(
                path,
                host,
                origin,
                Some("talent-proposal-command-2"),
                r#"{"entity":"proposal","id":"","applicationId":"talent-application-1","applicationVersion":1,"recommendation":"hire","scoreBps":8750,"evidence":"Strong interview evidence"}"#,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            seen.lock().unwrap().last().cloned().unwrap(),
            "proposal-create|talent-proposal-command-2|talent-application-1|keys"
        );

        server.abort();
    }

    #[tokio::test]
    async fn exact_router_preserves_route_fail_closed_semantics() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = talent_dispatcher_http_router(vec![target(seen.clone())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let path = "/api/v1/holdings/acme/talent";
        let host = "acme.example.test";
        let good_body = r#"{"entity":"candidate","legalName":"Anong Candidate"}"#;

        let (status, body, _) = http(
            addr,
            post(
                path,
                host,
                Some("https://evil.example.test"),
                Some("talent-command-1"),
                good_body,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        assert_eq!(body["error"]["message"], "Use the application origin.");

        let (status, body, _) = http(addr, post(path, host, None, None, good_body)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert_eq!(
            body["error"]["message"],
            "Idempotency-Key is required for this Talent command."
        );

        let (status, body, _) = http(
            addr,
            post(
                path,
                host,
                None,
                Some("talent-command-2"),
                r#"{"legalName":"Anong Candidate"}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "TALENT_ENTITY_REQUIRED");
        assert_eq!(
            body["error"]["message"],
            "Choose a registered Recruitment record type."
        );

        let (status, body, _) = http(
            addr,
            post(
                path,
                host,
                None,
                Some("talent-command-3"),
                r#"{"entity":"candidate","id":"talent-candidate-1","legalName":"Anong Candidate"}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "TALENT_ENTITY_REQUIRED");
        assert_eq!(
            body["error"]["message"],
            "Choose a registered Recruitment record type."
        );

        let (status, body, _) = http(
            addr,
            post(
                path,
                host,
                None,
                Some("talent-command-4"),
                r#"{"entity":"candidate-privacy","id":"talent-candidate-1","action":"hold","expectedVersion":1,"reason":"short","extra":true}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
        assert_eq!(
            body["error"]["message"],
            "Review the candidate privacy request."
        );

        let (status, body, _) = http(
            addr,
            post(
                path,
                host,
                None,
                Some("talent-command-5"),
                r#"{"entity":"candidate-privacy","id":"talent-candidate-1","action":"freeze","expectedVersion":1,"reason":"Independent privacy review"}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
        assert_eq!(
            body["error"]["message"],
            "Choose a registered candidate privacy action."
        );

        let (status, body, _) = http(
            addr,
            post(
                path,
                host,
                None,
                Some("talent-command-6"),
                r#"{"entity":"requisition","action":"approve","jobTitle":"Service specialist","openings":2,"targetStartDate":"2026-11-01","description":"Serve customer cases."}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "TALENT_REQUISITION_INVALID");
        assert_eq!(
            body["error"]["message"],
            "A new requisition does not accept a transition action."
        );

        let (status, body, _) = http(
            addr,
            post(
                path,
                host,
                None,
                Some("talent-command-7"),
                r#"{"entity":"requisition","id":"talent-req-1","action":"launch","expectedVersion":1,"reason":"Independent review"}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "TALENT_REQUISITION_INVALID");
        assert_eq!(
            body["error"]["message"],
            "Choose a registered requisition transition."
        );

        let oversized = "a".repeat(201);
        let (status, body, _) = http(
            addr,
            post(
                path,
                host,
                None,
                Some("talent-command-8"),
                &format!(
                    r#"{{"entity":"offer","id":"{oversized}","action":"send","expectedVersion":1,"reason":"Send the approved offer"}}"#
                ),
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "TALENT_RECORD_NOT_FOUND");
        assert_eq!(body["error"]["message"], "Talent record not found.");

        let (status, body, _) = http(
            addr,
            post(
                path,
                "evil.example.test",
                None,
                Some("talent-command-9"),
                good_body,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert_eq!(body["error"]["message"], "Not found.");
        let (status, body, _) = http(
            addr,
            post(
                &format!("{path}?extra=1"),
                host,
                None,
                Some("talent-command-9"),
                good_body,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "TALENT_CANDIDATE_INVALID");
        assert_eq!(
            body["error"]["message"],
            "Review the candidate details and try again."
        );
        let (status, body, _) = http(
            addr,
            post(path, host, None, Some("talent-command-9"), "{not-json"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "TALENT_CANDIDATE_INVALID");
        assert_eq!(
            body["error"]["message"],
            "Review the candidate details and try again."
        );
        let (status, _, _) = http(
            addr,
            format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert_eq!(status, 405);
        assert!(seen.lock().unwrap().is_empty());

        server.abort();
    }

    #[tokio::test]
    async fn requisition_create_bounds_count_unicode_scalars() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = talent_dispatcher_http_router(vec![target(seen.clone())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let path = "/api/v1/holdings/acme/talent";
        let host = "acme.example.test";
        let title = "ก".repeat(160);
        let description = "😀".repeat(3_000);
        let body = serde_json::json!({
            "entity": "requisition",
            "jobTitle": title,
            "openings": 1,
            "targetStartDate": "2026-11-01",
            "description": description,
        })
        .to_string();
        let (status, _, _) = http(
            addr,
            post(path, host, None, Some("talent-req-unicode-1"), &body),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(seen.lock().unwrap().len(), 1);

        let long_body = serde_json::json!({
            "entity": "requisition",
            "jobTitle": "ก".repeat(161),
            "openings": 1,
            "targetStartDate": "2026-11-01",
            "description": "Serve customer cases.",
        })
        .to_string();
        let (status, reply, _) = http(
            addr,
            post(path, host, None, Some("talent-req-unicode-2"), &long_body),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(reply["error"]["code"], "TALENT_REQUISITION_INVALID");
        assert_eq!(seen.lock().unwrap().len(), 1);

        server.abort();
    }

    #[tokio::test]
    async fn unconfigured_router_returns_legacy_unavailable() {
        let router = talent_dispatcher_http_router(vec![]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let path = "/api/v1/holdings/acme/talent";
        let host = "acme.example.test";

        let (status, body, _) = http(
            addr,
            post(
                path,
                host,
                Some("https://evil.example.test"),
                Some("talent-unconfigured-1"),
                r#"{"entity":"candidate","legalName":"Anong Candidate"}"#,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        assert_eq!(body["error"]["message"], "Use the application origin.");

        let (status, body, _) = http(
            addr,
            post(path, host, None, None, r#"{"entity":"candidate"}"#),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

        let cases: [(&str, &str, u16, &str, &str); 6] = [
            (
                r#"{"entity":"candidate-privacy","id":"talent-candidate-1","action":"hold","expectedVersion":1,"reason":"Independent privacy review"}"#,
                "talent-unconfigured-2",
                503,
                "NATIVE_TALENT_UNAVAILABLE",
                "The native Talent service is unavailable.",
            ),
            (
                r#"{"entity":"requisition","jobTitle":"Service specialist"}"#,
                "talent-unconfigured-3",
                503,
                "NATIVE_TALENT_REQUISITION_UNAVAILABLE",
                "The native Talent requisition command is unavailable.",
            ),
            (
                r#"{"entity":"requisition","id":"talent-req-1","action":"approve"}"#,
                "talent-unconfigured-4",
                503,
                "NATIVE_TALENT_LIFECYCLE_UNAVAILABLE",
                "The native Talent lifecycle command is unavailable.",
            ),
            (
                r#"{"entity":"candidate","legalName":"Anong Candidate"}"#,
                "talent-unconfigured-5",
                503,
                "NATIVE_TALENT_LIFECYCLE_UNAVAILABLE",
                "The native Talent lifecycle command is unavailable.",
            ),
            (
                r#"{"entity":"candidate","id":"talent-candidate-1","legalName":"Anong Candidate"}"#,
                "talent-unconfigured-6",
                422,
                "TALENT_ENTITY_REQUIRED",
                "Choose a registered Recruitment record type.",
            ),
            (
                r#"{"legalName":"Anong Candidate"}"#,
                "talent-unconfigured-7",
                422,
                "TALENT_ENTITY_REQUIRED",
                "Choose a registered Recruitment record type.",
            ),
        ];
        for (input, key, want_status, want_code, want_message) in cases {
            let (status, reply, _) = http(addr, post(path, host, None, Some(key), input)).await;
            assert_eq!(status, want_status, "{want_code}");
            assert_eq!(reply["error"]["code"], want_code);
            assert_eq!(reply["error"]["message"], want_message);
        }

        let (status, body, _) = http(
            addr,
            post(
                path,
                host,
                None,
                Some("talent-unconfigured-8"),
                r#"{"entity":"candidate-privacy","id":"talent-candidate-1","action":"hold","expectedVersion":1,"reason":"short","extra":true}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");

        server.abort();
    }
}
