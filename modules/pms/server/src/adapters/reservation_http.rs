//! Native PMS staff reservation HTTP ingress.
//!
//! Transport facts only: exact registered Host/Holding target, Origin,
//! Idempotency-Key, bounded JSON body and a bounded work-context selection.
//! Account session resolution, current IAM/assignment authority, the
//! serializable owner unit and the PMS actor remain composition
//! responsibilities behind [`PmsReservationHttpBackend`]. None of the context
//! values below are trusted as authority; composition must resolve and compare
//! them with the retained session before it builds a
//! [`crate::domain::reservation::PmsReservationActor`].
use crate::domain::reservation::{
    PmsReservationCancelInput, PmsReservationChangeInput, PmsReservationCommand,
    PmsReservationCommandInput, PmsReservationCreateInput, PmsReservationGuestInput,
    PmsReservationLine, PmsReservationOperation, invalid as command_invalid,
};
use crate::domain::room_board::cp_len;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, CompanyId, FailureKind,
};
use serde::Deserialize;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;
const QUERY_LIMIT: usize = 2 * 1024;
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

const CONTEXT: [&str; 4] = [
    "x-erpx-context-company",
    "x-erpx-context-revision",
    "x-erpx-context-assignment",
    "x-erpx-context-assignment-version",
];

pub type PmsReservationHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Selected work context supplied with the command. These are selectors for
/// composition to resolve against the retained Account session; they are not a
/// proof of authority, a staff label or a Company grant.
#[derive(Clone, Debug)]
pub struct PmsReservationHttpContext {
    pub company_id: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub assignment_id: String,
    pub revision: i64,
    pub assignment_version: i64,
}

pub struct PmsReservationHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub context: PmsReservationHttpContext,
    pub key: CommandKey,
    pub command: PmsReservationCommand,
}

#[derive(Clone, Debug)]
pub struct PmsReservationHttpResponse {
    /// Owner command result. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}
impl PmsReservationHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait PmsReservationHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: PmsReservationHttpCommandRequest<'a>,
    ) -> PmsReservationHttpFuture<'a, PmsReservationHttpResponse>;
}

pub struct PmsReservationHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn PmsReservationHttpBackend>,
}

struct PmsReservationHttpState {
    targets: BTreeMap<(String, String), PmsReservationHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    command_invalid()
}

fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your selected work context changed. Review the current workspace and role.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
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
    state: &'a PmsReservationHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PmsReservationHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex);
            let low = bytes.get(index + 2).copied().and_then(hex);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(malformed());
            };
            out.push(high * 16 + low);
            index += 3;
        } else if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| malformed())
}

fn whole(value: &str, minimum: i64) -> Result<i64, BusinessError> {
    let parsed = value.parse::<i64>().map_err(|_| context_changed())?;
    if !(minimum..=MAX_SAFE_INTEGER).contains(&parsed) || parsed.to_string() != value {
        return Err(context_changed());
    }
    Ok(parsed)
}

fn selector(value: String) -> Result<String, BusinessError> {
    if value.is_empty() || cp_len(&value) > 200 || value.chars().any(char::is_control) {
        return Err(malformed());
    }
    Ok(value)
}

fn context(
    headers: &HeaderMap,
    query: Option<&str>,
) -> Result<PmsReservationHttpContext, BusinessError> {
    let header = |name: &'static str| {
        unique_header(headers, HeaderName::from_static(name))?
            .ok_or_else(context_changed)
            .map(str::to_owned)
    };
    let company_id = CompanyId::new(header(CONTEXT[0])?).map_err(|_| context_changed())?;
    let revision = whole(&header(CONTEXT[1])?, 0)?;
    let assignment_id = AssignmentId::new(header(CONTEXT[2])?).map_err(|_| context_changed())?;
    let assignment_version = whole(&header(CONTEXT[3])?, 1)?;
    let (mut branch_slug, mut department_slug) = match query {
        Some(query) if !query.is_empty() => {
            if query.chars().count() > QUERY_LIMIT {
                return Err(malformed());
            }
            let mut branch = None;
            let mut department = None;
            let mut seen = std::collections::BTreeSet::new();
            for pair in query.split('&') {
                if pair.is_empty() {
                    continue;
                }
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                let name = percent_decode(name)?;
                let value = percent_decode(value)?;
                if !seen.insert(name.clone()) {
                    return Err(malformed());
                }
                match name.as_str() {
                    "branch" => branch = Some(selector(value)?),
                    "department" => department = Some(selector(value)?),
                    _ => return Err(malformed()),
                }
            }
            (branch, department)
        }
        _ => (None, None),
    };
    for (name, slot) in [
        ("x-erpx-workspace-branch", &mut branch_slug),
        ("x-erpx-workspace-department", &mut department_slug),
    ] {
        if let Some(value) = unique_header(headers, HeaderName::from_static(name))? {
            let value = selector(value.to_owned())?;
            match slot {
                Some(existing) if *existing != value => return Err(malformed()),
                _ => *slot = Some(value),
            }
        }
    }
    Ok(PmsReservationHttpContext {
        company_id: company_id.as_str().to_owned(),
        branch_slug,
        department_slug,
        assignment_id: assignment_id.as_str().to_owned(),
        revision,
        assignment_version,
    })
}

fn command_origin(
    target: &PmsReservationHttpTarget,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    if unique_header(headers, header::ORIGIN)? != Some(target.origin.as_str()) {
        return Err(origin_forbidden());
    }
    Ok(())
}

fn command_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    let key =
        unique_header(headers, HeaderName::from_static("idempotency-key"))?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })?;
    CommandKey::new(key)
}

fn command_content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
    if !unique_header(headers, header::CONTENT_TYPE)?.is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Err(command_invalid());
    }
    Ok(())
}

async fn command_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| {
            BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller hotel command request.")
        })?;
    if bytes.is_empty() {
        return Err(command_invalid());
    }
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| command_invalid())?;
    if !value.is_object() {
        return Err(command_invalid());
    }
    Ok(value)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GuestBody {
    name: String,
    email: String,
    phone: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RoomBody {
    type_id: String,
    rate_id: String,
    arrival: String,
    departure: String,
    adults: i64,
    #[serde(default)]
    child_ages: Vec<i64>,
    #[serde(default = "one")]
    quantity: i64,
}

fn one() -> i64 {
    1
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommandBody {
    operation: String,
    property_id: String,
    expected_version: i64,
    #[serde(default)]
    expected_reservation_version: Option<i64>,
    #[serde(default)]
    reservation_id: Option<String>,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    campaign_code: Option<String>,
    #[serde(default)]
    external_ref: Option<String>,
    #[serde(default)]
    group_name: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    guest_id: Option<String>,
    #[serde(default)]
    guest: Option<GuestBody>,
    #[serde(default)]
    block_id: Option<String>,
    #[serde(default)]
    quote: Option<String>,
    #[serde(default)]
    payment_pending: bool,
    #[serde(default)]
    currency: Option<String>,
    #[serde(default)]
    rooms: Vec<RoomBody>,
    #[serde(default)]
    fee: i64,
}

fn decode_command(value: serde_json::Value) -> Result<PmsReservationCommand, BusinessError> {
    let body: CommandBody = serde_json::from_value(value).map_err(|_| command_invalid())?;
    let operation = PmsReservationOperation::parse(&body.operation).ok_or_else(command_invalid)?;
    match operation {
        PmsReservationOperation::Create
            if body.reservation_id.is_some()
                || body.expected_reservation_version.is_some()
                || !body.reason.is_empty()
                || body.fee != 0 =>
        {
            return Err(command_invalid());
        }
        PmsReservationOperation::Change
            if body.source.is_some()
                || body.guest.is_some()
                || body.guest_id.is_some()
                || body.block_id.is_some()
                || body.quote.is_some()
                || body.payment_pending
                || body.currency.is_some()
                || body.fee != 0 =>
        {
            return Err(command_invalid());
        }
        PmsReservationOperation::Cancel
            if !body.rooms.is_empty()
                || body.source.is_some()
                || body.guest.is_some()
                || body.guest_id.is_some()
                || body.quote.is_some()
                || body.payment_pending
                || body.currency.is_some()
                || body.block_id.is_some() =>
        {
            return Err(command_invalid());
        }
        _ => {}
    }
    let rooms = body
        .rooms
        .into_iter()
        .map(|room| PmsReservationLine {
            type_id: room.type_id,
            rate_id: room.rate_id,
            arrival: room.arrival,
            departure: room.departure,
            adults: room.adults,
            child_ages: room.child_ages,
            quantity: room.quantity,
        })
        .collect::<Vec<_>>();
    let input = match operation {
        PmsReservationOperation::Create => {
            PmsReservationCommandInput::Create(PmsReservationCreateInput {
                guest_id: body.guest_id,
                guest: body.guest.map(|guest| PmsReservationGuestInput {
                    name: guest.name,
                    email: guest.email,
                    phone: guest.phone,
                }),
                source: body.source.ok_or_else(command_invalid)?,
                campaign_code: body.campaign_code.unwrap_or_default(),
                external_ref: body.external_ref.unwrap_or_default(),
                group_name: body.group_name.unwrap_or_default(),
                notes: body.notes.unwrap_or_default(),
                block_id: body.block_id.unwrap_or_default(),
                quote: body.quote,
                payment_pending: body.payment_pending,
                currency: body.currency,
                rooms,
            })
        }
        PmsReservationOperation::Change => {
            PmsReservationCommandInput::Change(PmsReservationChangeInput {
                reservation_id: body.reservation_id.ok_or_else(command_invalid)?,
                expected_reservation_version: body.expected_reservation_version,
                reason: body.reason,
                notes: body.notes,
                group_name: body.group_name,
                campaign_code: body.campaign_code,
                rooms,
            })
        }
        PmsReservationOperation::Cancel => {
            PmsReservationCommandInput::Cancel(PmsReservationCancelInput {
                reservation_id: body.reservation_id.ok_or_else(command_invalid)?,
                expected_reservation_version: body.expected_reservation_version,
                reason: body.reason,
                fee: body.fee,
            })
        }
    };
    let mut command = PmsReservationCommand {
        operation,
        property_id: body.property_id,
        expected_version: body.expected_version,
        input,
    };
    command.normalize();
    command.validate()?;
    Ok(command)
}

pub fn pms_reservation_router(
    targets: Vec<PmsReservationHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "PMS_RESERVATION_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/pms/reservation",
            post(command),
        )
        .with_state(Arc::new(PmsReservationHttpState {
            targets: configured,
        })))
}

async fn command(
    State(state): State<Arc<PmsReservationHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        command_origin(target, request.headers())?;
        let key = command_key(request.headers())?;
        command_content_type(request.headers())?;
        let selected = context(request.headers(), request.uri().query())?;
        let headers = request.headers().clone();
        let body = command_body(request).await?;
        let command = decode_command(body)?;
        target
            .backend
            .command(PmsReservationHttpCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                context: selected,
                headers: &headers,
                key,
                command,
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
    use super::{HeaderMap, HeaderName, HeaderValue, context, decode_command};
    use crate::domain::reservation::{PmsReservationCommandInput, PmsReservationOperation};
    use serde_json::json;

    fn create_body() -> serde_json::Value {
        json!({
            "operation": "reservation.create",
            "propertyId": "property",
            "expectedVersion": 1,
            "source": "front desk",
            "guest": {"name": "Guest", "email": "guest@example.test", "phone": "0800000000"},
            "rooms": [{
                "typeId": "type-1", "rateId": "rate-1",
                "arrival": "2026-11-04", "departure": "2026-11-06", "adults": 2
            }]
        })
    }

    #[test]
    fn create_accepts_quote_payment_pending_and_currency() {
        let mut body = create_body();
        body["quote"] = json!("{\"total\":1}");
        body["paymentPending"] = json!(true);
        body["currency"] = json!("THB");
        let command = decode_command(body).unwrap();
        assert_eq!(command.operation(), PmsReservationOperation::Create);
        let PmsReservationCommandInput::Create(input) = command.input else {
            panic!("create input");
        };
        assert_eq!(input.quote.as_deref(), Some("{\"total\":1}"));
        assert!(input.payment_pending);
        assert_eq!(input.currency.as_deref(), Some("THB"));
    }

    #[test]
    fn change_and_cancel_reject_create_only_quote_fields() {
        let mut change = create_body();
        change["operation"] = json!("reservation.change");
        change["reservationId"] = json!("reservation-1");
        change["reason"] = json!("Guest changed dates");
        change["quote"] = json!("{}");
        assert!(decode_command(change).is_err());

        let mut cancel = create_body();
        cancel["operation"] = json!("reservation.cancel");
        cancel["reservationId"] = json!("reservation-1");
        cancel["reason"] = json!("Guest cancelled");
        cancel["rooms"] = json!([]);
        cancel["currency"] = json!("THB");
        assert!(decode_command(cancel).is_err());

        let mut unknown = create_body();
        unknown["surprise"] = json!(true);
        assert!(decode_command(unknown).is_err());
    }

    #[test]
    fn oversized_quote_is_invalid() {
        let mut body = create_body();
        body["quote"] = json!("x".repeat(100_001));
        assert!(decode_command(body).is_err());
    }

    #[test]
    fn context_accepts_workspace_headers() {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-revision", "3"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-assignment-version", "2"),
            ("x-erpx-workspace-branch", "main"),
            ("x-erpx-workspace-department", "front-office"),
        ] {
            headers.insert(
                HeaderName::from_static(name),
                HeaderValue::from_static(value),
            );
        }
        let selected = context(&headers, None).unwrap();
        assert_eq!(selected.branch_slug.as_deref(), Some("main"));
        assert_eq!(selected.department_slug.as_deref(), Some("front-office"));
        let queried = context(&headers, Some("branch=main&department=front-office")).unwrap();
        assert_eq!(queried.branch_slug.as_deref(), Some("main"));
        let conflict = context(&headers, Some("branch=other")).unwrap_err();
        assert_eq!(conflict.code, "PMS_RESERVATION_REQUEST_INVALID");
    }
}

// ── Bare workspace-path decode (`POST /pms` + front catch-all) ──────────────
// Mirrors `decode_cashier_command`: root `{operation, propertyId,
// expectedVersion, input}` nested layout AND flat root layout, unknown
// fields fail closed with the family invalid code, retained TS engine
// defaults apply (`fee` defaults `0`). Scoped to `reservation.cancel`
// only: bare wire fields follow the retained TS engine input
// (`{id, reason, fee}`), not the exact-router `{reservationId, ...}`
// shape; the optional reservation-version guard travels as nested
// `input.expectedReservationVersion` or flat root
// `expectedReservationVersion`. `reservation.create`/`reservation.change`
// remain exact-router only and are rejected here.

fn bare_req_str(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<String, BusinessError> {
    object
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(command_invalid)
}

fn bare_opt_int(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<Option<i64>, BusinessError> {
    match object.get(key) {
        None => Ok(None),
        Some(value) => value.as_i64().map(Some).ok_or_else(command_invalid),
    }
}

fn bare_opt_int_or(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    default: i64,
) -> Result<i64, BusinessError> {
    Ok(bare_opt_int(object, key)?.unwrap_or(default))
}

fn bare_strict_keys(
    object: &serde_json::Map<String, serde_json::Value>,
    allowed: &[&str],
) -> Result<(), BusinessError> {
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(command_invalid());
    }
    Ok(())
}

const BARE_ENVELOPE: [&str; 4] = ["operation", "propertyId", "expectedVersion", "input"];

/// Decode one bare `reservation.cancel` command body.
pub fn decode_reservation_cancel_command(
    value: serde_json::Value,
) -> Result<PmsReservationCommand, BusinessError> {
    let root = value.as_object().ok_or_else(command_invalid)?;
    let operation = PmsReservationOperation::parse(
        root.get("operation")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(command_invalid)?,
    )
    .ok_or_else(command_invalid)?;
    if operation != PmsReservationOperation::Cancel {
        return Err(command_invalid());
    }
    let property_id = bare_req_str(root, "propertyId")?;
    let expected_version = root
        .get("expectedVersion")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(command_invalid)?;
    let (input, flat) = match root.get("input") {
        Some(value) => (value.as_object().ok_or_else(command_invalid)?, false),
        None => (root, true),
    };
    const ALLOWED: [&str; 4] = ["id", "reason", "fee", "expectedReservationVersion"];
    let reservation_id = bare_req_str(input, "id")?;
    let reason = bare_req_str(input, "reason")?;
    let fee = bare_opt_int_or(input, "fee", 0)?;
    let expected_reservation_version = bare_opt_int(input, "expectedReservationVersion")?;
    if flat {
        let mut root_allowed = BARE_ENVELOPE.to_vec();
        root_allowed.extend(ALLOWED.iter().copied());
        bare_strict_keys(root, &root_allowed)?;
    } else {
        bare_strict_keys(root, &BARE_ENVELOPE)?;
        bare_strict_keys(input, &ALLOWED)?;
    }
    let mut command = PmsReservationCommand {
        operation,
        property_id,
        expected_version,
        input: PmsReservationCommandInput::Cancel(PmsReservationCancelInput {
            reservation_id,
            expected_reservation_version,
            reason,
            fee,
        }),
    };
    command.normalize();
    command.validate()?;
    Ok(command)
}

#[cfg(test)]
mod bare_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_bare_nested_and_flat_layouts() {
        let nested = decode_reservation_cancel_command(json!({
            "operation": "reservation.cancel", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"id": "res-1", "reason": " Guest cancelled ", "expectedReservationVersion": 2}
        }))
        .unwrap();
        assert_eq!(nested.operation(), PmsReservationOperation::Cancel);
        match nested.input {
            PmsReservationCommandInput::Cancel(input) => {
                assert_eq!(input.reservation_id, "res-1");
                assert_eq!(input.reason, "Guest cancelled");
                assert_eq!(input.fee, 0);
                assert_eq!(input.expected_reservation_version, Some(2));
            }
            other => panic!("unexpected input {other:?}"),
        }
        let flat = decode_reservation_cancel_command(json!({
            "operation": "reservation.cancel", "propertyId": "prop-1", "expectedVersion": 4,
            "id": "res-2", "reason": "Guest cancelled", "fee": 500
        }))
        .unwrap();
        match flat.input {
            PmsReservationCommandInput::Cancel(input) => {
                assert_eq!(input.reservation_id, "res-2");
                assert_eq!(input.fee, 500);
                assert_eq!(input.expected_reservation_version, None);
            }
            other => panic!("unexpected input {other:?}"),
        }
    }

    #[test]
    fn rejects_unknown_op_field_and_bad_envelope() {
        for body in [
            json!({"operation": "reservation.create", "propertyId": "p", "expectedVersion": 1, "input": {"id": "r", "reason": "Guest cancelled"}}),
            json!({"operation": "reservation.cancel", "propertyId": "p", "expectedVersion": 1, "input": {"id": "r", "reason": "Guest cancelled", "extra": 1}}),
            json!({"operation": "reservation.cancel", "propertyId": "p", "expectedVersion": 1, "input": {"id": "r"}}),
            json!({"operation": "reservation.cancel", "propertyId": "p", "expectedVersion": 1.5, "input": {"id": "r", "reason": "Guest cancelled"}}),
            json!({"operation": "reservation.cancel", "propertyId": "p", "expectedVersion": 1, "id": "r", "reason": "Guest cancelled", "bogus": 1}),
        ] {
            let error = decode_reservation_cancel_command(body).unwrap_err();
            assert_eq!(error.code, "PMS_RESERVATION_REQUEST_INVALID");
        }
    }
}
