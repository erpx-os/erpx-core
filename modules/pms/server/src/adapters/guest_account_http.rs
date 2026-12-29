//! Native PMS guest-account/charge command HTTP ingress.
//!
//! Transport facts only: exact registered Host/Holding target, Origin,
//! Idempotency-Key, bounded JSON body and a bounded work-context selection.
//! Account session resolution, current IAM/assignment authority, the
//! serializable owner unit and the PMS actor remain composition
//! responsibilities behind [`PmsGuestAccountHttpBackend`]. None of the context
//! values below are trusted as authority; composition must resolve and compare
//! them with the retained session before it builds a
//! [`crate::domain::guest_account::PmsGuestAccountActor`].
use crate::domain::guest_account::{
    PmsAdjustmentInput, PmsChargeAddInput, PmsChargeImportInput, PmsCorrectionRequestInput,
    PmsCorrectionReviewInput, PmsGuestAccountCloseInput, PmsGuestAccountCommand,
    PmsGuestAccountCreditInput, PmsGuestAccountInput, PmsGuestAccountMergeInput,
    PmsGuestAccountOpenInput, PmsGuestAccountOperation, PmsGuestAccountUpdateInput,
    PmsTransferInput, invalid as command_invalid,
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

const BODY_LIMIT: usize = 16 * 1024;
const QUERY_LIMIT: usize = 2 * 1024;
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

const CONTEXT: [&str; 4] = [
    "x-erpx-context-company",
    "x-erpx-context-revision",
    "x-erpx-context-assignment",
    "x-erpx-context-assignment-version",
];

pub type PmsGuestAccountHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Selected work context supplied with the command. These are selectors for
/// composition to resolve against the retained Account session; they are not a
/// proof of authority, a staff label or a Company grant.
#[derive(Clone, Debug)]
pub struct PmsGuestAccountHttpContext {
    pub company_id: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub assignment_id: String,
    pub revision: i64,
    pub assignment_version: i64,
}

pub struct PmsGuestAccountHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub context: PmsGuestAccountHttpContext,
    pub key: CommandKey,
    pub command: PmsGuestAccountCommand,
}

#[derive(Clone, Debug)]
pub struct PmsGuestAccountHttpResponse {
    /// Owner command result. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}
impl PmsGuestAccountHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait PmsGuestAccountHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: PmsGuestAccountHttpCommandRequest<'a>,
    ) -> PmsGuestAccountHttpFuture<'a, PmsGuestAccountHttpResponse>;
}

pub struct PmsGuestAccountHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn PmsGuestAccountHttpBackend>,
}

struct PmsGuestAccountHttpState {
    targets: BTreeMap<(String, String), PmsGuestAccountHttpTarget>,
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
    state: &'a PmsGuestAccountHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PmsGuestAccountHttpTarget, BusinessError> {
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
) -> Result<PmsGuestAccountHttpContext, BusinessError> {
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
    Ok(PmsGuestAccountHttpContext {
        company_id: company_id.as_str().to_owned(),
        branch_slug,
        department_slug,
        assignment_id: assignment_id.as_str().to_owned(),
        revision,
        assignment_version,
    })
}

fn command_origin(
    target: &PmsGuestAccountHttpTarget,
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
            BusinessError::invalid(
                "BODY_TOO_LARGE",
                "Use a smaller guest account command request.",
            )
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
struct CreateBody {
    /// Peeked before decoding this shape; kept so unknown-field rejection still
    /// sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    guest_id: String,
    #[serde(default)]
    reservation_id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateBody {
    /// Peeked before decoding this shape; kept so unknown-field rejection still
    /// sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    account_id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChargeAddBody {
    /// Peeked before decoding this shape; kept so unknown-field rejection still
    /// sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    guest_account_id: String,
    price: i64,
    description: String,
    #[serde(default)]
    stay_id: String,
    #[serde(default)]
    source_key: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChargeImportBody {
    /// Peeked before decoding this shape; kept so unknown-field rejection still
    /// sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    guest_account_id: String,
    #[serde(default)]
    stay_id: String,
    source_key: String,
    description: String,
    net: i64,
    service: i64,
    tax: i64,
    total: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AdjustmentBody {
    /// Peeked before decoding this shape; kept so unknown-field rejection still
    /// sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    guest_account_id: String,
    #[serde(default)]
    original_entry_id: String,
    description: String,
    net: i64,
    service: i64,
    tax: i64,
    total: i64,
    #[serde(default)]
    source_key: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreditBody {
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    #[serde(alias = "id")]
    account_id: String,
    credit_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CloseBody {
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    #[serde(alias = "id")]
    account_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MergeBody {
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    #[serde(alias = "id")]
    account_id: String,
    to_guest_account_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CorrectionRequestBody {
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    entry_id: String,
    reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CorrectionReviewBody {
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    correction_id: String,
    correction_version: i64,
    action: String,
    reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TransferBody {
    /// Peeked before decoding this shape; kept so unknown-field rejection still
    /// sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    expected_version: i64,
    entry_id: String,
    to_guest_account_id: String,
    reason: String,
}

fn decode_command(value: serde_json::Value) -> Result<PmsGuestAccountCommand, BusinessError> {
    let operation = value
        .get("operation")
        .and_then(serde_json::Value::as_str)
        .and_then(PmsGuestAccountOperation::parse)
        .ok_or_else(command_invalid)?;
    let mut command = match operation {
        PmsGuestAccountOperation::Create => {
            let body: CreateBody = serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsGuestAccountCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsGuestAccountInput::Create(PmsGuestAccountOpenInput {
                    guest_id: body.guest_id,
                    reservation_id: body.reservation_id,
                    name: body.name,
                }),
            }
        }
        PmsGuestAccountOperation::Update => {
            let body: UpdateBody = serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsGuestAccountCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsGuestAccountInput::Update(PmsGuestAccountUpdateInput {
                    account_id: body.account_id,
                    name: body.name,
                }),
            }
        }
        PmsGuestAccountOperation::ChargeAdd => {
            let body: ChargeAddBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsGuestAccountCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsGuestAccountInput::ChargeAdd(PmsChargeAddInput {
                    account_id: body.guest_account_id,
                    price: body.price,
                    description: body.description,
                    stay_id: body.stay_id,
                    source_key: body.source_key,
                }),
            }
        }
        PmsGuestAccountOperation::ChargeImport => {
            let body: ChargeImportBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsGuestAccountCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsGuestAccountInput::ChargeImport(PmsChargeImportInput {
                    account_id: body.guest_account_id,
                    stay_id: body.stay_id,
                    source_key: body.source_key,
                    description: body.description,
                    net: body.net,
                    service: body.service,
                    tax: body.tax,
                    total: body.total,
                }),
            }
        }
        PmsGuestAccountOperation::Adjustment => {
            let body: AdjustmentBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsGuestAccountCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsGuestAccountInput::Adjustment(PmsAdjustmentInput {
                    account_id: body.guest_account_id,
                    original_entry_id: body.original_entry_id,
                    description: body.description,
                    net: body.net,
                    service: body.service,
                    tax: body.tax,
                    total: body.total,
                    source_key: body.source_key,
                }),
            }
        }
        PmsGuestAccountOperation::Transfer => {
            let body: TransferBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsGuestAccountCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsGuestAccountInput::Transfer(PmsTransferInput {
                    entry_id: body.entry_id,
                    to_account_id: body.to_guest_account_id,
                    reason: body.reason,
                }),
            }
        }
        PmsGuestAccountOperation::Credit => {
            let body: CreditBody = serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsGuestAccountCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsGuestAccountInput::Credit(PmsGuestAccountCreditInput {
                    account_id: body.account_id,
                    credit_id: body.credit_id,
                }),
            }
        }
        PmsGuestAccountOperation::Close => {
            let body: CloseBody = serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsGuestAccountCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsGuestAccountInput::Close(PmsGuestAccountCloseInput {
                    account_id: body.account_id,
                }),
            }
        }
        PmsGuestAccountOperation::Merge => {
            let body: MergeBody = serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsGuestAccountCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsGuestAccountInput::Merge(PmsGuestAccountMergeInput {
                    account_id: body.account_id,
                    to_account_id: body.to_guest_account_id,
                }),
            }
        }
        PmsGuestAccountOperation::CorrectionRequest => {
            let body: CorrectionRequestBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            PmsGuestAccountCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsGuestAccountInput::CorrectionRequest(PmsCorrectionRequestInput {
                    entry_id: body.entry_id,
                    reason: body.reason,
                }),
            }
        }
        PmsGuestAccountOperation::CorrectionReview => {
            let body: CorrectionReviewBody =
                serde_json::from_value(value).map_err(|_| command_invalid())?;
            let approve = match body.action.as_str() {
                "approve" => true,
                "reject" => false,
                _ => return Err(command_invalid()),
            };
            PmsGuestAccountCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                input: PmsGuestAccountInput::CorrectionReview(PmsCorrectionReviewInput {
                    correction_id: body.correction_id,
                    expected_version: body.correction_version,
                    approve,
                    reason: body.reason,
                }),
            }
        }
    };
    command.normalize();
    command.validate()?;
    Ok(command)
}

pub fn pms_guest_account_router(
    targets: Vec<PmsGuestAccountHttpTarget>,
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
                "PMS_GUEST_ACCOUNT_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/pms/guest-account",
            post(command),
        )
        .with_state(Arc::new(PmsGuestAccountHttpState {
            targets: configured,
        })))
}

async fn command(
    State(state): State<Arc<PmsGuestAccountHttpState>>,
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
            .command(PmsGuestAccountHttpCommandRequest {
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
// defaults apply. Divergences from the exact-router shape, following the
// retained TS engine inputs where one exists: `guest_account.create`
// takes the bare `{reservationId, name}` input — the engine derives the
// guest from the reservation, while the Rust owner contract requires an
// explicit guest, so the decoder also accepts the exact-router
// `guestId` and a pure-bare create without it fails closed at domain
// validation instead of minting a wrong guest link. `guest_account.update`
// and `guest_account.adjustment` have no retained engine case, so their
// exact-router shapes are retained. `charge.add` keeps the bare
// `{guestAccountId, price, description}` core plus the exact-router
// optional `stayId`/`sourceKey`. `charge.import_pos` is POS-only (the
// bare TS entry rejects it before the engine) and is rejected here.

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

fn bare_opt_str_or(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    default: &str,
) -> Result<String, BusinessError> {
    match object.get(key) {
        None => Ok(default.to_owned()),
        Some(value) => value
            .as_str()
            .map(str::to_owned)
            .ok_or_else(command_invalid),
    }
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

/// Decode one bare guest-account/charge command body.
pub fn decode_guest_account_command(
    value: serde_json::Value,
) -> Result<PmsGuestAccountCommand, BusinessError> {
    let root = value.as_object().ok_or_else(command_invalid)?;
    let operation = PmsGuestAccountOperation::parse(
        root.get("operation")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(command_invalid)?,
    )
    .ok_or_else(command_invalid)?;
    if operation == PmsGuestAccountOperation::ChargeImport {
        return Err(command_invalid());
    }
    let property_id = bare_req_str(root, "propertyId")?;
    let expected_version = bare_req_int(root, "expectedVersion")?;
    let (input, flat) = match root.get("input") {
        Some(value) => (value.as_object().ok_or_else(command_invalid)?, false),
        None => (root, true),
    };
    let (decoded, allowed): (PmsGuestAccountInput, &[&str]) = match operation {
        PmsGuestAccountOperation::Create => (
            PmsGuestAccountInput::Create(PmsGuestAccountOpenInput {
                guest_id: bare_opt_str_or(input, "guestId", "")?,
                reservation_id: bare_req_str(input, "reservationId")?,
                name: bare_req_str(input, "name")?,
            }),
            &["guestId", "reservationId", "name"][..],
        ),
        PmsGuestAccountOperation::Update => (
            PmsGuestAccountInput::Update(PmsGuestAccountUpdateInput {
                account_id: bare_req_str(input, "accountId")?,
                name: bare_req_str(input, "name")?,
            }),
            &["accountId", "name"][..],
        ),
        PmsGuestAccountOperation::ChargeAdd => (
            PmsGuestAccountInput::ChargeAdd(PmsChargeAddInput {
                account_id: bare_req_str(input, "guestAccountId")?,
                price: bare_req_int(input, "price")?,
                description: bare_req_str(input, "description")?,
                stay_id: bare_opt_str_or(input, "stayId", "")?,
                source_key: bare_opt_str_or(input, "sourceKey", "")?,
            }),
            &["guestAccountId", "price", "description", "stayId", "sourceKey"][..],
        ),
        PmsGuestAccountOperation::Adjustment => (
            PmsGuestAccountInput::Adjustment(PmsAdjustmentInput {
                account_id: bare_req_str(input, "guestAccountId")?,
                original_entry_id: bare_opt_str_or(input, "originalEntryId", "")?,
                description: bare_req_str(input, "description")?,
                net: bare_req_int(input, "net")?,
                service: bare_req_int(input, "service")?,
                tax: bare_req_int(input, "tax")?,
                total: bare_req_int(input, "total")?,
                source_key: bare_opt_str_or(input, "sourceKey", "")?,
            }),
            &[
                "guestAccountId",
                "originalEntryId",
                "description",
                "net",
                "service",
                "tax",
                "total",
                "sourceKey",
            ][..],
        ),
        PmsGuestAccountOperation::Transfer => (
            PmsGuestAccountInput::Transfer(PmsTransferInput {
                entry_id: bare_req_str(input, "entryId")?,
                to_account_id: bare_req_str(input, "toGuestAccountId")?,
                reason: bare_req_str(input, "reason")?,
            }),
            &["entryId", "toGuestAccountId", "reason"][..],
        ),
        PmsGuestAccountOperation::Credit => (
            PmsGuestAccountInput::Credit(PmsGuestAccountCreditInput {
                account_id: bare_req_str(input, "id")?,
                credit_id: bare_req_str(input, "creditId")?,
            }),
            &["id", "creditId"][..],
        ),
        PmsGuestAccountOperation::Close => (
            PmsGuestAccountInput::Close(PmsGuestAccountCloseInput {
                account_id: bare_req_str(input, "id")?,
            }),
            &["id"][..],
        ),
        PmsGuestAccountOperation::Merge => (
            PmsGuestAccountInput::Merge(PmsGuestAccountMergeInput {
                account_id: bare_req_str(input, "id")?,
                to_account_id: bare_req_str(input, "toGuestAccountId")?,
            }),
            &["id", "toGuestAccountId"][..],
        ),
        PmsGuestAccountOperation::CorrectionRequest => (
            PmsGuestAccountInput::CorrectionRequest(PmsCorrectionRequestInput {
                entry_id: bare_req_str(input, "id")?,
                reason: bare_req_str(input, "reason")?,
            }),
            &["id", "reason"][..],
        ),
        PmsGuestAccountOperation::CorrectionReview => {
            let action = bare_req_str(input, "action")?;
            let approve = match action.as_str() {
                "approve" => true,
                "reject" => false,
                _ => return Err(command_invalid()),
            };
            (
                PmsGuestAccountInput::CorrectionReview(PmsCorrectionReviewInput {
                    correction_id: bare_req_str(input, "id")?,
                    expected_version: bare_req_int(input, "expectedVersion")?,
                    approve,
                    reason: bare_req_str(input, "reason")?,
                }),
                &["id", "expectedVersion", "action", "reason"][..],
            )
        }
        PmsGuestAccountOperation::ChargeImport => unreachable!("charge.import_pos rejected above"),
    };
    if flat {
        let mut root_allowed = BARE_ENVELOPE.to_vec();
        root_allowed.extend(allowed.iter().copied());
        bare_strict_keys(root, &root_allowed)?;
    } else {
        bare_strict_keys(root, &BARE_ENVELOPE)?;
        bare_strict_keys(input, allowed)?;
    }
    let mut command = PmsGuestAccountCommand {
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
        let nested = decode_guest_account_command(json!({
            "operation": "charge.add", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"guestAccountId": "acct-1", "price": 1500, "description": " Minibar "}
        }))
        .unwrap();
        match nested.input {
            PmsGuestAccountInput::ChargeAdd(input) => {
                assert_eq!(input.account_id, "acct-1");
                assert_eq!(input.price, 1500);
                assert_eq!(input.description, "Minibar");
                assert_eq!(input.stay_id, "");
            }
            other => panic!("unexpected input {other:?}"),
        }
        let flat = decode_guest_account_command(json!({
            "operation": "guest_account.create", "propertyId": "prop-1", "expectedVersion": 4,
            "guestId": "guest-1", "reservationId": "res-1", "name": " Song "
        }))
        .unwrap();
        match flat.input {
            PmsGuestAccountInput::Create(input) => {
                assert_eq!(input.guest_id, "guest-1");
                assert_eq!(input.reservation_id, "res-1");
                assert_eq!(input.name, "Song");
            }
            other => panic!("unexpected input {other:?}"),
        }
        let transfer = decode_guest_account_command(json!({
            "operation": "guest_account.transfer", "propertyId": "prop-1", "expectedVersion": 5,
            "input": {"entryId": "entry-1", "toGuestAccountId": "acct-2", "reason": "Wrong bill"}
        }))
        .unwrap();
        assert_eq!(transfer.operation(), PmsGuestAccountOperation::Transfer);
    }

    #[test]
    fn rejects_unknown_op_field_and_bad_envelope() {
        for body in [
            json!({"operation": "charge.import_pos", "propertyId": "p", "expectedVersion": 1, "input": {"guestAccountId": "a", "stayId": "s", "sourceKey": "k", "description": "d", "net": 1, "service": 0, "tax": 0, "total": 1}}),
            json!({"operation": "charge.add", "propertyId": "p", "expectedVersion": 1, "input": {"guestAccountId": "a", "price": 1, "description": "d", "extra": 1}}),
            json!({"operation": "charge.add", "propertyId": "p", "expectedVersion": 1.5, "input": {"guestAccountId": "a", "price": 1, "description": "d"}}),
            json!({"operation": "guest_account.create", "propertyId": "p", "expectedVersion": 1, "input": {"reservationId": "r", "name": "n"}}),
            json!({"operation": "charge.add", "propertyId": "p", "expectedVersion": 1, "guestAccountId": "a", "price": 1, "description": "d", "bogus": 1}),
        ] {
            let error = decode_guest_account_command(body).unwrap_err();
            assert_eq!(error.code, "PMS_GUEST_ACCOUNT_REQUEST_INVALID");
        }
    }

    #[test]
    fn decodes_bare_lifecycle_layouts() {
        let credit = decode_guest_account_command(json!({
            "operation": "guest_account.credit", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"id": "acct-1", "creditId": "credit-1"}
        }))
        .unwrap();
        match credit.input {
            PmsGuestAccountInput::Credit(input) => {
                assert_eq!(input.account_id, "acct-1");
                assert_eq!(input.credit_id, "credit-1");
            }
            other => panic!("unexpected input {other:?}"),
        }
        let close = decode_guest_account_command(json!({
            "operation": "guest_account.close", "propertyId": "prop-1", "expectedVersion": 4,
            "id": "acct-1"
        }))
        .unwrap();
        match close.input {
            PmsGuestAccountInput::Close(input) => assert_eq!(input.account_id, "acct-1"),
            other => panic!("unexpected input {other:?}"),
        }
        let merge = decode_guest_account_command(json!({
            "operation": "guest_account.merge", "propertyId": "prop-1", "expectedVersion": 5,
            "input": {"id": "acct-1", "toGuestAccountId": "acct-2"}
        }))
        .unwrap();
        match merge.input {
            PmsGuestAccountInput::Merge(input) => {
                assert_eq!(input.account_id, "acct-1");
                assert_eq!(input.to_account_id, "acct-2");
            }
            other => panic!("unexpected input {other:?}"),
        }
        let bad = decode_guest_account_command(json!({
            "operation": "guest_account.close", "propertyId": "prop-1", "expectedVersion": 4,
            "input": {"id": "acct-1", "extra": 1}
        }))
        .unwrap_err();
        assert_eq!(bad.code, "PMS_GUEST_ACCOUNT_REQUEST_INVALID");
    }

    #[test]
    fn decodes_exact_lifecycle_layouts() {
        let credit = decode_command(json!({
            "operation": "guest_account.credit", "propertyId": "prop-1", "expectedVersion": 3,
            "accountId": "acct-1", "creditId": "credit-1"
        }))
        .unwrap();
        assert_eq!(credit.operation(), PmsGuestAccountOperation::Credit);
        let close = decode_command(json!({
            "operation": "guest_account.close", "propertyId": "prop-1", "expectedVersion": 4,
            "accountId": "acct-1"
        }))
        .unwrap();
        assert_eq!(close.operation(), PmsGuestAccountOperation::Close);
        let merge = decode_command(json!({
            "operation": "guest_account.merge", "propertyId": "prop-1", "expectedVersion": 5,
            "accountId": "acct-1", "toGuestAccountId": "acct-2"
        }))
        .unwrap();
        assert_eq!(merge.operation(), PmsGuestAccountOperation::Merge);
        let bad = decode_command(json!({
            "operation": "guest_account.merge", "propertyId": "prop-1", "expectedVersion": 5,
            "accountId": "acct-1", "toGuestAccountId": "acct-2", "bogus": 1
        }))
        .unwrap_err();
        assert_eq!(bad.code, "PMS_GUEST_ACCOUNT_REQUEST_INVALID");
    }

    #[test]
    fn decodes_exact_lifecycle_id_layouts() {
        let credit = decode_command(json!({
            "operation": "guest_account.credit", "propertyId": "prop-1", "expectedVersion": 3,
            "id": "acct-1", "creditId": "credit-1"
        }))
        .unwrap();
        match credit.input {
            PmsGuestAccountInput::Credit(input) => assert_eq!(input.account_id, "acct-1"),
            other => panic!("unexpected input {other:?}"),
        }
        let close = decode_command(json!({
            "operation": "guest_account.close", "propertyId": "prop-1", "expectedVersion": 4,
            "id": "acct-1"
        }))
        .unwrap();
        match close.input {
            PmsGuestAccountInput::Close(input) => assert_eq!(input.account_id, "acct-1"),
            other => panic!("unexpected input {other:?}"),
        }
        let merge = decode_command(json!({
            "operation": "guest_account.merge", "propertyId": "prop-1", "expectedVersion": 5,
            "id": "acct-1", "toGuestAccountId": "acct-2"
        }))
        .unwrap();
        match merge.input {
            PmsGuestAccountInput::Merge(input) => {
                assert_eq!(input.account_id, "acct-1");
                assert_eq!(input.to_account_id, "acct-2");
            }
            other => panic!("unexpected input {other:?}"),
        }
        let bad = decode_command(json!({
            "operation": "guest_account.close", "propertyId": "prop-1", "expectedVersion": 4,
            "id": "acct-1", "accountId": "acct-2"
        }))
        .unwrap_err();
        assert_eq!(bad.code, "PMS_GUEST_ACCOUNT_REQUEST_INVALID");
    }

    #[test]
    fn decodes_correction_request_and_review_bare_and_exact() {
        let request = decode_guest_account_command(json!({
            "operation": "charge.correction.request", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {"id": "entry-1", "reason": "Wrong charge posted"}
        }))
        .unwrap();
        match request.input {
            PmsGuestAccountInput::CorrectionRequest(input) => {
                assert_eq!(input.entry_id, "entry-1");
                assert_eq!(input.reason, "Wrong charge posted");
            }
            other => panic!("unexpected input {other:?}"),
        }
        let review = decode_guest_account_command(json!({
            "operation": "charge.correction.review", "propertyId": "prop-1", "expectedVersion": 4,
            "input": {"id": "pms-correction-1", "expectedVersion": 1, "action": "reject", "reason": "Confirmed incorrect charge"}
        }))
        .unwrap();
        match review.input {
            PmsGuestAccountInput::CorrectionReview(input) => {
                assert_eq!(input.correction_id, "pms-correction-1");
                assert_eq!(input.expected_version, 1);
                assert!(!input.approve);
            }
            other => panic!("unexpected input {other:?}"),
        }
        let bad_action = decode_guest_account_command(json!({
            "operation": "charge.correction.review", "propertyId": "prop-1", "expectedVersion": 4,
            "input": {"id": "pms-correction-1", "expectedVersion": 1, "action": "void", "reason": "Confirmed incorrect charge"}
        }))
        .unwrap_err();
        assert_eq!(bad_action.code, "PMS_GUEST_ACCOUNT_REQUEST_INVALID");
        let exact = decode_command(json!({
            "operation": "charge.correction.review", "propertyId": "prop-1", "expectedVersion": 4,
            "correctionId": "pms-correction-1", "correctionVersion": 1, "action": "approve", "reason": "Confirmed incorrect charge"
        }))
        .unwrap();
        match exact.input {
            PmsGuestAccountInput::CorrectionReview(input) => assert!(input.approve),
            other => panic!("unexpected input {other:?}"),
        }
    }

    #[test]
    fn context_accepts_workspace_branch_headers() {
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
        assert_eq!(conflict.code, "PMS_GUEST_ACCOUNT_REQUEST_INVALID");
    }
}
