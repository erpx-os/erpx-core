//! Native PMS room/housekeeping command HTTP ingress.
//!
//! Transport facts only: exact registered Host/Holding target, Origin,
//! Idempotency-Key, bounded JSON body and a bounded work-context selection.
//! Account session resolution, current IAM/assignment authority, the People
//! assignment scope for a task owner, the serializable owner unit and the PMS
//! actor remain composition responsibilities behind [`PmsRoomCommandHttpBackend`].
//! None of the context values below are trusted as authority; composition must
//! resolve and compare them with the retained session before it builds a
//! [`crate::domain::room_command::PmsRoomCommandActor`].
use crate::domain::room_board::cp_len;
use crate::domain::room_command::{
    PmsBlockCreateInput, PmsMaintenanceOpenInput, PmsRoomCommand, PmsRoomCommandInput,
    PmsRoomCommandOperation, PmsRoomSaveInput, PmsRoomTypeSaveInput, PmsTaskCreateInput,
    PmsTaskKind, PmsTaskPriority, invalid as command_invalid,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, CompanyId, FailureKind,
};
use serde::Deserialize;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 16 * 1024;
const QUERY_LIMIT: usize = 2 * 1024;
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

const CONTEXT: [&str; 4] = [
    "x-erpx-context-company",
    "x-erpx-context-revision",
    "x-erpx-context-assignment",
    "x-erpx-context-assignment-version",
];

pub type PmsRoomCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Selected work context supplied with the command. These are selectors for
/// composition to resolve against the retained Account session; they are not a
/// proof of authority, a staff label or a Company grant.
#[derive(Clone, Debug)]
pub struct PmsRoomCommandHttpContext {
    pub company_id: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub assignment_id: String,
    pub revision: i64,
    pub assignment_version: i64,
}

pub struct PmsRoomCommandHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub context: PmsRoomCommandHttpContext,
    pub key: CommandKey,
    pub command: PmsRoomCommand,
}

#[derive(Clone, Debug)]
pub struct PmsRoomCommandHttpResponse {
    /// Owner command result. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}
impl PmsRoomCommandHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait PmsRoomCommandHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: PmsRoomCommandHttpCommandRequest<'a>,
    ) -> PmsRoomCommandHttpFuture<'a, PmsRoomCommandHttpResponse>;
}

pub struct PmsRoomCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn PmsRoomCommandHttpBackend>,
}

struct PmsRoomCommandHttpState {
    targets: BTreeMap<(String, String), PmsRoomCommandHttpTarget>,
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
    state: &'a PmsRoomCommandHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PmsRoomCommandHttpTarget, BusinessError> {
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
) -> Result<PmsRoomCommandHttpContext, BusinessError> {
    let header = |name: &'static str| {
        unique_header(headers, HeaderName::from_static(name))?
            .ok_or_else(context_changed)
            .map(str::to_owned)
    };
    let company_id = CompanyId::new(header(CONTEXT[0])?).map_err(|_| context_changed())?;
    let revision = whole(&header(CONTEXT[1])?, 0)?;
    let assignment_id = AssignmentId::new(header(CONTEXT[2])?).map_err(|_| context_changed())?;
    let assignment_version = whole(&header(CONTEXT[3])?, 1)?;
    let (branch_slug, department_slug) = match query {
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
    Ok(PmsRoomCommandHttpContext {
        company_id: company_id.as_str().to_owned(),
        branch_slug,
        department_slug,
        assignment_id: assignment_id.as_str().to_owned(),
        revision,
        assignment_version,
    })
}

fn command_origin(
    target: &PmsRoomCommandHttpTarget,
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
            BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller room command request.")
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

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RoomTypeSaveBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    #[serde(default)]
    type_id: Option<String>,
    name: String,
    capacity: i64,
    #[serde(default)]
    amenities: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SaveBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    room_id: Option<String>,
    number: String,
    type_id: String,
    #[serde(default)]
    building: String,
    #[serde(default)]
    floor: String,
    #[serde(default = "default_true")]
    active: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DndBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    room_id: String,
    dnd: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ObserveBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    room_id: String,
    occupied: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TaskCreateBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    room_id: String,
    #[serde(rename = "type")]
    kind: String,
    date: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TaskAssignBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    task_id: String,
    assignee_id: String,
    priority: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TaskProgressBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    task_id: String,
    #[serde(default)]
    checked: Vec<String>,
    #[serde(default)]
    notes: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TaskInspectBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    task_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MaintenanceOpenBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    room_id: String,
    from: String,
    to: String,
    reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlockRefBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    block_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlockCreateBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    name: String,
    type_id: String,
    from: String,
    to: String,
    release_date: String,
    quantity: i64,
}

fn decode_command(value: serde_json::Value) -> Result<PmsRoomCommand, BusinessError> {
    let operation = value
        .get("operation")
        .and_then(serde_json::Value::as_str)
        .and_then(PmsRoomCommandOperation::parse)
        .ok_or_else(command_invalid)?;
    let mut command = match operation {
        PmsRoomCommandOperation::RoomTypeSave => {
            let body: RoomTypeSaveBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsRoomCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsRoomCommandInput::RoomTypeSave(PmsRoomTypeSaveInput {
                    type_id: body.type_id,
                    name: body.name,
                    capacity: body.capacity,
                    amenities: body.amenities,
                }),
            }
        }
        PmsRoomCommandOperation::Save => {
            let body: SaveBody = serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsRoomCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsRoomCommandInput::Save(PmsRoomSaveInput {
                    room_id: body.room_id,
                    number: body.number,
                    type_id: body.type_id,
                    building: body.building,
                    floor: body.floor,
                    active: body.active,
                }),
            }
        }
        PmsRoomCommandOperation::Dnd => {
            let body: DndBody = serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsRoomCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsRoomCommandInput::Dnd {
                    room_id: body.room_id,
                    dnd: body.dnd,
                },
            }
        }
        PmsRoomCommandOperation::Observe => {
            let body: ObserveBody = serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsRoomCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsRoomCommandInput::Observe {
                    room_id: body.room_id,
                    occupied: body.occupied,
                },
            }
        }
        PmsRoomCommandOperation::TaskCreate => {
            let body: TaskCreateBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsRoomCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsRoomCommandInput::TaskCreate(PmsTaskCreateInput {
                    room_id: body.room_id,
                    kind: PmsTaskKind::parse(&body.kind).ok_or_else(command_invalid)?,
                    date: body.date,
                }),
            }
        }
        PmsRoomCommandOperation::TaskAssign => {
            let body: TaskAssignBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsRoomCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsRoomCommandInput::TaskAssign {
                    task_id: body.task_id,
                    assignee_id: body.assignee_id,
                    priority: PmsTaskPriority::parse(&body.priority).ok_or_else(command_invalid)?,
                },
            }
        }
        PmsRoomCommandOperation::TaskStart | PmsRoomCommandOperation::TaskComplete => {
            let body: TaskProgressBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            let input = if operation == PmsRoomCommandOperation::TaskStart {
                PmsRoomCommandInput::TaskStart {
                    task_id: body.task_id,
                    checked: body.checked,
                    notes: body.notes,
                }
            } else {
                PmsRoomCommandInput::TaskComplete {
                    task_id: body.task_id,
                    checked: body.checked,
                    notes: body.notes,
                }
            };
            PmsRoomCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input,
            }
        }
        PmsRoomCommandOperation::TaskInspect => {
            let body: TaskInspectBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsRoomCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsRoomCommandInput::TaskInspect {
                    task_id: body.task_id,
                },
            }
        }
        PmsRoomCommandOperation::MaintenanceOpen => {
            let body: MaintenanceOpenBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsRoomCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsRoomCommandInput::MaintenanceOpen(PmsMaintenanceOpenInput {
                    room_id: body.room_id,
                    from: body.from,
                    to: body.to,
                    reason: body.reason,
                }),
            }
        }
        PmsRoomCommandOperation::MaintenanceClose => {
            let body: BlockRefBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsRoomCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsRoomCommandInput::MaintenanceClose {
                    block_id: body.block_id,
                },
            }
        }
        PmsRoomCommandOperation::BlockCreate => {
            let body: BlockCreateBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsRoomCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsRoomCommandInput::BlockCreate(PmsBlockCreateInput {
                    name: body.name,
                    type_id: body.type_id,
                    from: body.from,
                    to: body.to,
                    release_date: body.release_date,
                    quantity: body.quantity,
                }),
            }
        }
        PmsRoomCommandOperation::BlockRelease => {
            let body: BlockRefBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsRoomCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsRoomCommandInput::BlockRelease {
                    block_id: body.block_id,
                },
            }
        }
    };
    command.normalize();
    command.validate()?;
    Ok(command)
}

pub fn pms_room_command_router(
    targets: Vec<PmsRoomCommandHttpTarget>,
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
                "PMS_ROOM_COMMAND_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/pms/room-command",
            post(command),
        )
        .with_state(Arc::new(PmsRoomCommandHttpState {
            targets: configured,
        })))
}

async fn command(
    State(state): State<Arc<PmsRoomCommandHttpState>>,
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
            .command(PmsRoomCommandHttpCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                context: selected,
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

// ── Bare workspace-path decode (`POST /pms` + front catch-all) ──────────────
// Mirrors `decode_cashier_command`: root `{operation, propertyId,
// expectedVersion, input}` nested layout AND flat root layout, unknown
// fields fail closed with the family invalid code, retained TS engine
// defaults apply. Bare wire fields follow the retained TS engine inputs
// (`{id, ...}` refs and `type` for `task.create`), not the exact-router
// named-id shapes (`{taskId, ...}`, `{blockId}`, `{roomId}` for `room.dnd`).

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

fn bare_opt_str(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<Option<String>, BusinessError> {
    match object.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .map(|value| Some(value.to_owned()))
            .ok_or_else(command_invalid),
    }
}

fn bare_opt_str_or(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    default: &str,
) -> Result<String, BusinessError> {
    Ok(bare_opt_str(object, key)?.unwrap_or_else(|| default.to_owned()))
}

fn bare_req_int(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<i64, BusinessError> {
    object
        .get(key)
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(command_invalid)
}

fn bare_req_bool(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<bool, BusinessError> {
    object
        .get(key)
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(command_invalid)
}

fn bare_opt_bool_or(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    default: bool,
) -> Result<bool, BusinessError> {
    match object.get(key) {
        None => Ok(default),
        Some(value) => value.as_bool().ok_or_else(command_invalid),
    }
}

fn bare_str_list(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<Vec<String>, BusinessError> {
    match object.get(key) {
        None => Ok(Vec::new()),
        Some(serde_json::Value::Array(values)) => values
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(command_invalid)
            })
            .collect(),
        Some(_) => Err(command_invalid()),
    }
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

/// Decode one bare room/housekeeping command body.
pub fn decode_room_command(
    value: serde_json::Value,
) -> Result<PmsRoomCommand, BusinessError> {
    let root = value.as_object().ok_or_else(command_invalid)?;
    let operation = PmsRoomCommandOperation::parse(
        root.get("operation")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(command_invalid)?,
    )
    .ok_or_else(command_invalid)?;
    let property_id = bare_req_str(root, "propertyId")?;
    let expected_version = bare_req_int(root, "expectedVersion")?;
    let (input, flat) = match root.get("input") {
        Some(value) => (value.as_object().ok_or_else(command_invalid)?, false),
        None => (root, true),
    };
    let ref_id = |input: &serde_json::Map<String, serde_json::Value>| {
        bare_req_str(input, "id")
    };
    let (decoded, allowed): (PmsRoomCommandInput, &[&str]) = match operation {
        PmsRoomCommandOperation::RoomTypeSave => (
            PmsRoomCommandInput::RoomTypeSave(PmsRoomTypeSaveInput {
                type_id: bare_opt_str(input, "id")?,
                name: bare_req_str(input, "name")?,
                capacity: bare_req_int(input, "capacity")?,
                amenities: bare_opt_str_or(input, "amenities", "")?,
            }),
            &["id", "name", "capacity", "amenities"][..],
        ),
        PmsRoomCommandOperation::Save => (
            PmsRoomCommandInput::Save(PmsRoomSaveInput {
                room_id: bare_opt_str(input, "id")?,
                number: bare_req_str(input, "number")?,
                type_id: bare_req_str(input, "typeId")?,
                building: bare_opt_str_or(input, "building", "")?,
                floor: bare_opt_str_or(input, "floor", "")?,
                active: bare_opt_bool_or(input, "active", true)?,
            }),
            &["id", "number", "typeId", "building", "floor", "active"][..],
        ),
        PmsRoomCommandOperation::Dnd => (
            PmsRoomCommandInput::Dnd {
                room_id: ref_id(input)?,
                dnd: bare_req_bool(input, "dnd")?,
            },
            &["id", "dnd"][..],
        ),
        PmsRoomCommandOperation::Observe => (
            PmsRoomCommandInput::Observe {
                room_id: ref_id(input)?,
                occupied: bare_req_bool(input, "occupied")?,
            },
            &["id", "occupied"][..],
        ),
        PmsRoomCommandOperation::TaskCreate => (
            PmsRoomCommandInput::TaskCreate(PmsTaskCreateInput {
                room_id: bare_req_str(input, "roomId")?,
                kind: PmsTaskKind::parse(&bare_req_str(input, "type")?)
                    .ok_or_else(command_invalid)?,
                date: bare_req_str(input, "date")?,
            }),
            &["roomId", "type", "date"][..],
        ),
        PmsRoomCommandOperation::TaskAssign => (
            PmsRoomCommandInput::TaskAssign {
                task_id: ref_id(input)?,
                assignee_id: bare_req_str(input, "assigneeId")?,
                priority: PmsTaskPriority::parse(&bare_req_str(input, "priority")?)
                    .ok_or_else(command_invalid)?,
            },
            &["id", "assigneeId", "priority"][..],
        ),
        PmsRoomCommandOperation::TaskStart => (
            PmsRoomCommandInput::TaskStart {
                task_id: ref_id(input)?,
                checked: bare_str_list(input, "checked")?,
                notes: bare_opt_str_or(input, "notes", "")?,
            },
            &["id", "checked", "notes"][..],
        ),
        PmsRoomCommandOperation::TaskComplete => (
            PmsRoomCommandInput::TaskComplete {
                task_id: ref_id(input)?,
                checked: bare_str_list(input, "checked")?,
                notes: bare_opt_str_or(input, "notes", "")?,
            },
            &["id", "checked", "notes"][..],
        ),
        PmsRoomCommandOperation::TaskInspect => (
            PmsRoomCommandInput::TaskInspect {
                task_id: ref_id(input)?,
            },
            &["id"][..],
        ),
        PmsRoomCommandOperation::MaintenanceOpen => (
            PmsRoomCommandInput::MaintenanceOpen(PmsMaintenanceOpenInput {
                room_id: bare_req_str(input, "roomId")?,
                from: bare_req_str(input, "from")?,
                to: bare_req_str(input, "to")?,
                reason: bare_req_str(input, "reason")?,
            }),
            &["roomId", "from", "to", "reason"][..],
        ),
        PmsRoomCommandOperation::MaintenanceClose => (
            PmsRoomCommandInput::MaintenanceClose {
                block_id: ref_id(input)?,
            },
            &["id"][..],
        ),
        PmsRoomCommandOperation::BlockCreate => (
            PmsRoomCommandInput::BlockCreate(PmsBlockCreateInput {
                name: bare_req_str(input, "name")?,
                type_id: bare_req_str(input, "typeId")?,
                from: bare_req_str(input, "from")?,
                to: bare_req_str(input, "to")?,
                release_date: bare_req_str(input, "releaseDate")?,
                quantity: bare_req_int(input, "quantity")?,
            }),
            &["name", "typeId", "from", "to", "releaseDate", "quantity"][..],
        ),
        PmsRoomCommandOperation::BlockRelease => (
            PmsRoomCommandInput::BlockRelease {
                block_id: ref_id(input)?,
            },
            &["id"][..],
        ),
    };
    if flat {
        let mut root_allowed = BARE_ENVELOPE.to_vec();
        root_allowed.extend(allowed.iter().copied());
        bare_strict_keys(root, &root_allowed)?;
    } else {
        bare_strict_keys(root, &BARE_ENVELOPE)?;
        bare_strict_keys(input, allowed)?;
    }
    let mut command = PmsRoomCommand {
        operation,
        property_id,
        expected_version,
        input: decoded,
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
        let nested = decode_room_command(json!({
            "operation": "task.create", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"roomId": "room-1", "type": "departure", "date": "2026-11-04"}
        }))
        .unwrap();
        match nested.input {
            PmsRoomCommandInput::TaskCreate(input) => {
                assert_eq!(input.room_id, "room-1");
                assert_eq!(input.kind, PmsTaskKind::Departure);
            }
            other => panic!("unexpected input {other:?}"),
        }
        let flat = decode_room_command(json!({
            "operation": "room.save", "propertyId": "prop-1", "expectedVersion": 4,
            "number": " 101 ", "typeId": "type-1"
        }))
        .unwrap();
        match flat.input {
            PmsRoomCommandInput::Save(input) => {
                assert_eq!(input.room_id, None);
                assert_eq!(input.number, "101");
                assert!(input.active);
            }
            other => panic!("unexpected input {other:?}"),
        }
        let assign = decode_room_command(json!({
            "operation": "task.assign", "propertyId": "prop-1", "expectedVersion": 5,
            "input": {"id": "task-1", "assigneeId": "user-1", "priority": "urgent"}
        }))
        .unwrap();
        match assign.input {
            PmsRoomCommandInput::TaskAssign { task_id, priority, .. } => {
                assert_eq!(task_id, "task-1");
                assert_eq!(priority, PmsTaskPriority::Urgent);
            }
            other => panic!("unexpected input {other:?}"),
        }
        let start = decode_room_command(json!({
            "operation": "task.start", "propertyId": "prop-1", "expectedVersion": 6,
            "input": {"id": "task-1", "checked": [" sheets "]}
        }))
        .unwrap();
        match start.input {
            PmsRoomCommandInput::TaskStart { checked, notes, .. } => {
                assert_eq!(checked, ["sheets"]);
                assert_eq!(notes, "");
            }
            other => panic!("unexpected input {other:?}"),
        }
    }

    #[test]
    fn rejects_unknown_op_field_and_bad_envelope() {
        for body in [
            json!({"operation": "rate.save", "propertyId": "p", "expectedVersion": 1, "input": {"id": "t"}}),
            json!({"operation": "room.dnd", "propertyId": "p", "expectedVersion": 1, "input": {"id": "r", "dnd": true, "extra": 1}}),
            json!({"operation": "room.dnd", "propertyId": "p", "expectedVersion": 1, "input": {"id": "r"}}),
            json!({"operation": "room.dnd", "propertyId": "p", "expectedVersion": 1.5, "input": {"id": "r", "dnd": true}}),
            json!({"operation": "task.inspect", "propertyId": "p", "expectedVersion": 1, "id": "t", "bogus": 1}),
        ] {
            let error = decode_room_command(body).unwrap_err();
            assert_eq!(error.code, "PMS_ROOM_COMMAND_REQUEST_INVALID");
        }
    }
}
