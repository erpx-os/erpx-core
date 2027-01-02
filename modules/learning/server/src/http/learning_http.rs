//! Native Learning HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, one bounded Learning
//! path, one strict JSON command and business-error mapping. Normal Account
//! session resolution, selected Company/branch/department scope, purchase
//! admission and the serializable owner unit remain composition
//! responsibilities behind [`LearningHttpBackend`].
use crate::plan::learning_plan_execute::{MAX_ROWS, unavailable};
use crate::executive::domain::{
    CompletionBreakdown, LearningMetricProjection, LearningMetricSourceSelection, OverdueBreakdown,
};
use crate::plan::native_plan_sql::plan_kind_compiled;
use crate::records::record_scope::{LearningRecordScopeActor, LearningSourceScopeSurface, learning_source_read_scope_for_surface};
use crate::eligibility::domain::{BenefitConsumptionCommand, EligibilityQuery};
use crate::catalogue::domain::{
    AssignmentAction, AssignmentChange, AssignmentQueueCursor, AssignmentQueueQuery,
    AssignmentRequest, Attendance, CertificateRevocation, DEFAULT_ASSIGNMENT_QUEUE_LIMIT,
    MAX_ASSIGNMENT_QUEUE_LIMIT,
    CourseAction, CourseChange, CourseRequest, request_invalid, trim_js,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 32 * 1024;
const PLAN_BODY_LIMIT: usize = 64 * 1024;

/// Mirrors the retained bridge `Number.isSafeInteger` bound for metric ranges.
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

pub type LearningHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum LearningHttpCommand {
    Workspace {
        personal: bool,
    },
    AssignmentQueue {
        personal: bool,
        query: AssignmentQueueQuery,
    },
    Detail {
        assignment_id: String,
    },
    CourseDetail {
        course_id: String,
    },
    EligibilityFacts {
        query: EligibilityQuery,
    },
    ExecutiveMetric {
        projection: LearningMetricProjection,
        source: Option<LearningHttpMetricSource>,
        access_only: bool,
    },
    CreateCourse {
        input: CourseRequest,
        idempotency_key: String,
    },
    ChangeCourse {
        course_id: String,
        input: CourseChange,
        idempotency_key: String,
    },
    CreateAssignment {
        input: AssignmentRequest,
        idempotency_key: String,
    },
    ChangeAssignment {
        assignment_id: String,
        input: AssignmentChange,
        idempotency_key: String,
    },
    RevokeCertificate {
        certificate_id: String,
        input: CertificateRevocation,
        idempotency_key: String,
    },
    ConsumeBenefit {
        input: BenefitConsumptionCommand,
        idempotency_key: String,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LearningHttpMetricSource {
    pub label: String,
    pub unit: Option<String>,
    pub page: u32,
    pub record_id: Option<String>,
}

impl LearningHttpMetricSource {
    pub fn selection(&self) -> LearningMetricSourceSelection<'_> {
        LearningMetricSourceSelection {
            label: &self.label,
            unit: self.unit.as_deref(),
            page: self.page,
            record_id: self.record_id.as_deref(),
        }
    }

    fn valid(&self) -> bool {
        !self.label.is_empty()
            && self.label.chars().count() <= 1024
            && self
                .unit
                .as_ref()
                .is_none_or(|unit| unit.chars().count() <= 128)
            && self.page > 0
            && self.record_id.as_deref().is_none_or(valid_id)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum ExecutiveMetric {
    LearningCompletions,
    OverdueRequiredLearning,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum ExecutiveBreakdown {
    Default,
    Month,
    Branch,
    Department,
    Status,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ExecutiveMetricInput {
    metric: ExecutiveMetric,
    breakdown: ExecutiveBreakdown,
    from: Option<i64>,
    to_exclusive: Option<i64>,
    source: Option<LearningHttpMetricSource>,
    #[serde(default)]
    access_only: bool,
}

impl ExecutiveMetricInput {
    fn command(self) -> Result<LearningHttpCommand, BusinessError> {
        if self.access_only && self.source.is_some() {
            return Err(malformed());
        }
        if !self
            .source
            .as_ref()
            .is_none_or(LearningHttpMetricSource::valid)
        {
            return Err(malformed());
        }
        let projection = match (self.metric, self.from, self.to_exclusive) {
            (ExecutiveMetric::LearningCompletions, Some(from), Some(to_exclusive))
                if from < to_exclusive
                    && (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&from)
                    && (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&to_exclusive) =>
            {
                let breakdown = match self.breakdown {
                    ExecutiveBreakdown::Default | ExecutiveBreakdown::Month => {
                        CompletionBreakdown::Month
                    }
                    ExecutiveBreakdown::Branch => CompletionBreakdown::Branch,
                    ExecutiveBreakdown::Department => CompletionBreakdown::Department,
                    ExecutiveBreakdown::Status => return Err(malformed()),
                };
                LearningMetricProjection::Completions {
                    from,
                    to_exclusive,
                    breakdown,
                }
            }
            (ExecutiveMetric::OverdueRequiredLearning, None, None) => {
                let breakdown = match self.breakdown {
                    ExecutiveBreakdown::Default => OverdueBreakdown::Course,
                    ExecutiveBreakdown::Status => OverdueBreakdown::Status,
                    ExecutiveBreakdown::Branch => OverdueBreakdown::Branch,
                    ExecutiveBreakdown::Department => OverdueBreakdown::Department,
                    ExecutiveBreakdown::Month => return Err(malformed()),
                };
                LearningMetricProjection::OverdueRequired { breakdown }
            }
            _ => return Err(malformed()),
        };
        Ok(LearningHttpCommand::ExecutiveMetric {
            projection,
            source: self.source,
            access_only: self.access_only,
        })
    }
}

pub struct LearningHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: LearningHttpCommand,
}

#[derive(Clone, Debug)]
pub struct LearningHttpResponse {
    /// Owner data. The backend adds the validated current context.
    pub data: Value,
    pub context: Value,
}

impl LearningHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope and owner-unit adapter. The router
/// never mints a session, actor, Company, permission or purchase.
pub trait LearningHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: LearningHttpRequest<'a>,
    ) -> LearningHttpFuture<'a, LearningHttpResponse>;
}

pub type LearningPlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

pub struct LearningPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [Value],
}

pub struct LearningPlanScopeRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub surface: &'a str,
    pub sql: &'a str,
    pub values: &'a [Value],
}

pub trait LearningPlanExecutePort: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: LearningPlanExecuteRequest<'a>,
    ) -> LearningPlanExecuteFuture<'a>;

    fn execute_scope<'a>(
        &'a self,
        _request: LearningPlanScopeRequest<'a>,
    ) -> LearningPlanExecuteFuture<'a> {
        Box::pin(async move { Err(unavailable()) })
    }
}

pub struct LearningHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn LearningHttpBackend>,
}

struct LearningHttpState {
    targets: BTreeMap<(String, String), LearningHttpTarget>,
    plan_executor: Option<Arc<dyn LearningPlanExecutePort>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    request_invalid()
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "LEARNING_CONFIGURATION_INVALID",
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
fn valid_id(value: &str) -> bool {
    RecordId::new(value.to_owned()).is_ok()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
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
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| malformed())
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
    state: &'a LearningHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a LearningHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn ensure_no_query(request: &Request) -> Result<(), BusinessError> {
    match request.uri().query() {
        None | Some("") => Ok(()),
        Some(_) => Err(malformed()),
    }
}
fn workspace_query(
    request: &Request,
) -> Result<(bool, Option<AssignmentQueueQuery>), BusinessError> {
    let Some(query) = request.uri().query().filter(|value| !value.is_empty()) else {
        return Ok((false, None));
    };
    if query.chars().count() > 8192 {
        return Err(malformed());
    }
    let mut personal = None;
    let mut search = None;
    let mut status = None;
    let mut limit = None;
    let mut after_updated_at = None;
    let mut after_id = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            return Err(malformed());
        }
        let (key, value) = pair.split_once('=').ok_or_else(malformed)?;
        match key {
            "personal" if personal.is_none() => {
                personal = Some(match value {
                    "true" => true,
                    "false" => false,
                    _ => return Err(malformed()),
                });
            }
            "q" if search.is_none() => search = Some(percent_decode(value)?),
            "status" if status.is_none() => status = Some(percent_decode(value)?),
            "limit" if limit.is_none() => {
                limit = Some(value.parse::<i64>().map_err(|_| malformed())?);
            }
            "after_updated_at" if after_updated_at.is_none() => {
                after_updated_at = Some(value.parse::<i64>().map_err(|_| malformed())?);
            }
            "after_id" if after_id.is_none() => after_id = Some(percent_decode(value)?),
            _ => return Err(malformed()),
        }
    }
    let queued = search.is_some()
        || status.is_some()
        || limit.is_some()
        || after_updated_at.is_some()
        || after_id.is_some();
    if !queued {
        return Ok((personal.unwrap_or(false), None));
    }
    if after_updated_at.is_some() != after_id.is_some() {
        return Err(malformed());
    }
    let term = search
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let queue_limit = limit.unwrap_or(DEFAULT_ASSIGNMENT_QUEUE_LIMIT as i64);
    if !(1..=MAX_ASSIGNMENT_QUEUE_LIMIT as i64).contains(&queue_limit) {
        return Err(malformed());
    }
    let queue = AssignmentQueueQuery {
        search: term,
        status,
        limit: queue_limit as usize,
        cursor: match (after_updated_at, after_id) {
            (Some(updated_at), Some(id)) => Some(AssignmentQueueCursor { updated_at, id }),
            _ => None,
        },
    };
    queue.validate().map_err(|_| malformed())?;
    Ok((personal.unwrap_or(false), Some(queue)))
}
fn eligibility_query(
    request: &Request,
    person_id: &str,
) -> Result<EligibilityQuery, BusinessError> {
    let Some(query) = request.uri().query().filter(|value| !value.is_empty()) else {
        return Err(malformed());
    };
    if query.chars().count() > 8192 {
        return Err(malformed());
    }
    let mut code = None;
    let mut effective_date = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            return Err(malformed());
        }
        let (key, value) = pair.split_once('=').ok_or_else(malformed)?;
        if key == "code" && code.is_none() {
            code = Some(percent_decode(value)?);
        } else if key == "effectiveDate" && effective_date.is_none() {
            effective_date = Some(percent_decode(value)?);
        } else {
            return Err(malformed());
        }
    }
    EligibilityQuery {
        person_id: person_id.to_owned(),
        eligibility_code: code.ok_or_else(malformed)?,
        effective_date: effective_date.ok_or_else(malformed)?,
    }
    .validate()
    .map_err(|_| malformed())
}
async fn ensure_empty_body(request: Request) -> Result<(), BusinessError> {
    let bytes = to_bytes(request.into_body(), 0)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(malformed())
    }
}
async fn strict_json<T: DeserializeOwned>(request: Request) -> Result<T, BusinessError> {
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
    serde_json::from_slice(&bytes).map_err(|_| malformed())
}
async fn strict_body(request: Request) -> Result<Value, BusinessError> {
    let value: Value = strict_json(request).await?;
    if !value.is_object() {
        return Err(malformed());
    }
    Ok(value)
}
fn strict_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let value =
        unique_header(headers, HeaderName::from_static("idempotency-key"))?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Idempotency-Key is required for this Learning command.",
            )
        })?;
    CommandKey::new(value.to_owned())?;
    Ok(value.to_owned())
}

// Mirrors Benefits `command_http.rs` plan helpers: bounded actor facts
// only; no SQL crosses the wire. Learning adds `scope_bool` because the
// TS wrapper sends the four history flags as required booleans.
fn scope_text(value: &Value, key: &str) -> Result<Option<String>, BusinessError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.chars().count() <= 512 => Ok(Some(text.clone())),
        _ => Err(malformed()),
    }
}
fn scope_required(value: &Value, key: &str) -> Result<String, BusinessError> {
    scope_text(value, key)?
        .filter(|text| !text.is_empty() && text.chars().count() <= 256)
        .ok_or_else(malformed)
}
fn scope_strings(value: &Value, key: &str) -> Result<Vec<String>, BusinessError> {
    let items = value
        .get(key)
        .and_then(Value::as_array)
        .filter(|items| items.len() <= 256)
        .ok_or_else(malformed)?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let text = item
            .as_str()
            .filter(|text| text.chars().count() <= 256)
            .ok_or_else(malformed)?;
        out.push(text.to_owned());
    }
    Ok(out)
}
fn scope_bool(value: &Value, key: &str) -> Result<bool, BusinessError> {
    match value.get(key) {
        Some(Value::Bool(flag)) => Ok(*flag),
        _ => Err(malformed()),
    }
}
fn plan_source_scope(scope: &Value) -> Result<Value, BusinessError> {
    let surface = scope_required(scope, "surface")?;
    let scheduled = scope
        .get("scheduled")
        .and_then(Value::as_str)
        .filter(|text| text.chars().count() <= 32768)
        .ok_or_else(malformed)?
        .to_owned();
    let actor = scope
        .get("actor")
        .filter(|value| value.is_object())
        .ok_or_else(malformed)?;
    let facts = LearningRecordScopeActor {
        company_id: scope_required(actor, "companyId")?,
        branch_id: scope_text(actor, "branchId")?,
        department_id: scope_text(actor, "departmentId")?,
        assignment_id: scope_required(actor, "assignmentId")?,
        user_id: scope_required(actor, "userId")?,
        role: scope_required(actor, "role")?,
        permissions: scope_strings(actor, "permissions")?,
        modules: scope_strings(actor, "modules")?,
        history_courses: scope_bool(actor, "historyCourses")?,
        history_assignments: scope_bool(actor, "historyAssignments")?,
        history_results: scope_bool(actor, "historyResults")?,
        history_certificates: scope_bool(actor, "historyCertificates")?,
        scheduled,
    };
    let surface = match surface.as_str() {
        "records" => LearningSourceScopeSurface::Records,
        "staff" => LearningSourceScopeSurface::Staff,
        "inbox" => LearningSourceScopeSurface::Inbox,
        _ => return Err(malformed()),
    };
    let (sql, binds) = learning_source_read_scope_for_surface(&facts, surface);
    let values: Vec<Value> = binds
        .iter()
        .map(|bind| match bind {
            Some(text) => serde_json::json!(text),
            None => Value::Null,
        })
        .collect();
    Ok(serde_json::json!({"statements": [{"sql": sql, "values": values}]}))
}
fn plan_read_body(body: &[u8]) -> Result<Value, BusinessError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| malformed())?;
    if let Some(scope) = value.get("sourceScope") {
        return plan_source_scope(scope);
    }
    let kind = value
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(malformed)?;
    let values = value
        .get("values")
        .and_then(Value::as_array)
        .filter(|items| items.len() <= 256)
        .ok_or_else(malformed)?;
    let (sql, planned) = plan_kind_compiled(kind, values).ok_or_else(malformed)?;
    Ok(serde_json::json!({"statements": [{"sql": sql, "values": planned}]}))
}

pub fn learning_http_router(targets: Vec<LearningHttpTarget>) -> Result<Router, BusinessError> {
    learning_http_router_with_plan_executor(targets, None)
}

pub fn learning_http_router_with_plan_executor(
    targets: Vec<LearningHttpTarget>,
    plan_executor: Option<Arc<dyn LearningPlanExecutePort>>,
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
            "/api/v1/holdings/{holding_slug}/learning",
            get(read_exact).post(command_exact),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/learning/workspace",
            get(read_workspace),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/learning/assignments/{assignment_id}",
            get(read_detail).post(change_assignment),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/learning/eligibility/{person_id}",
            get(read_eligibility),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/learning/executive-metric",
            post(read_executive_metric),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/learning/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/learning/courses",
            post(create_course),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/learning/courses/{course_id}",
            get(read_course).post(change_course),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/learning/assignments",
            post(create_assignment),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/learning/certificates/{certificate_id}/revoke",
            post(revoke_certificate),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/learning/benefits/consumption",
            post(consume_benefit),
        )
        .with_state(Arc::new(LearningHttpState {
            targets: configured,
            plan_executor,
        })))
}

async fn read_workspace(
    State(state): State<Arc<LearningHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let (personal, queue) = workspace_query(&request)?;
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        let command = match queue {
            Some(query) => LearningHttpCommand::AssignmentQueue { personal, query },
            None => LearningHttpCommand::Workspace { personal },
        };
        target
            .backend
            .execute(LearningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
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

async fn read_executive_metric(
    State(state): State<Arc<LearningHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if unique_header(request.headers(), header::ORIGIN)?
            .is_some_and(|origin| origin != target.origin)
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "LEARNING_ORIGIN_FORBIDDEN",
                "Use the registered Holding origin.",
            ));
        }
        let headers = request.headers().clone();
        let body: ExecutiveMetricInput = strict_json(request).await?;
        target
            .backend
            .execute(LearningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: body.command()?,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

fn executed_rows(data: Value, rows: Value) -> Result<Value, BusinessError> {
    let valid = rows
        .as_array()
        .is_some_and(|items| items.len() <= MAX_ROWS && items.iter().all(Value::is_object));
    if !valid {
        return Err(unavailable());
    }
    let mut data = data;
    if let Value::Object(object) = &mut data {
        object.insert("rows".to_owned(), rows);
    }
    Ok(data)
}

async fn planned_with_rows(
    state: &LearningHttpState,
    target: &LearningHttpTarget,
    headers: &HeaderMap,
    body: &[u8],
    data: Value,
) -> Result<Value, BusinessError> {
    let Some(executor) = &state.plan_executor else {
        return Ok(data);
    };
    let parsed: Value = serde_json::from_slice(body).map_err(|_| malformed())?;
    if let Some(scope) = parsed.get("sourceScope") {
        let surface = scope
            .get("surface")
            .and_then(Value::as_str)
            .ok_or_else(malformed)?;
        let sql = data["statements"][0]["sql"]
            .as_str()
            .ok_or_else(unavailable)?
            .to_owned();
        let values = data["statements"][0]["values"]
            .as_array()
            .cloned()
            .ok_or_else(unavailable)?;
        let rows = executor
            .execute_scope(LearningPlanScopeRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers,
                surface,
                sql: &sql,
                values: &values,
            })
            .await?;
        return executed_rows(data, rows);
    }
    let Some(kind) = parsed.get("kind").and_then(Value::as_str) else {
        return Ok(data);
    };
    let values = parsed
        .get("values")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let rows = executor
        .execute_plan(LearningPlanExecuteRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
            kind,
            values: &values,
        })
        .await?;
    executed_rows(data, rows)
}

async fn plan_read(
    State(state): State<Arc<LearningHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        ensure_no_query(&request)?;
        let target = target(&state, request.headers(), &slug)?;
        let headers = request.headers().clone();
        let body = to_bytes(request.into_body(), PLAN_BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let data = plan_read_body(&body)?;
        planned_with_rows(&state, target, &headers, &body, data).await
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn read_detail(
    State(state): State<Arc<LearningHttpState>>,
    Path((slug, assignment_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&assignment_id) {
            return Err(missing());
        }
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(LearningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: LearningHttpCommand::Detail { assignment_id },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_course(
    State(state): State<Arc<LearningHttpState>>,
    Path((slug, course_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&course_id) {
            return Err(missing());
        }
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(LearningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: LearningHttpCommand::CourseDetail { course_id },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_eligibility(
    State(state): State<Arc<LearningHttpState>>,
    Path((slug, person_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if !valid_id(&person_id) {
            return Err(missing());
        }
        let query = eligibility_query(&request, &person_id)?;
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(LearningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: LearningHttpCommand::EligibilityFacts { query },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn create_course(
    State(state): State<Arc<LearningHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: CourseRequest = serde_json::from_value(body).map_err(|_| malformed())?;
        target
            .backend
            .execute(LearningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: LearningHttpCommand::CreateCourse {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn change_course(
    State(state): State<Arc<LearningHttpState>>,
    Path((slug, course_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&course_id) {
            return Err(missing());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: CourseChange = serde_json::from_value(body).map_err(|_| malformed())?;
        target
            .backend
            .execute(LearningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: LearningHttpCommand::ChangeCourse {
                    course_id,
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn create_assignment(
    State(state): State<Arc<LearningHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: AssignmentRequest = serde_json::from_value(body).map_err(|_| malformed())?;
        target
            .backend
            .execute(LearningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: LearningHttpCommand::CreateAssignment {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn change_assignment(
    State(state): State<Arc<LearningHttpState>>,
    Path((slug, assignment_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&assignment_id) {
            return Err(missing());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: AssignmentChange = serde_json::from_value(body).map_err(|_| malformed())?;
        target
            .backend
            .execute(LearningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: LearningHttpCommand::ChangeAssignment {
                    assignment_id,
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn revoke_certificate(
    State(state): State<Arc<LearningHttpState>>,
    Path((slug, certificate_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&certificate_id) {
            return Err(missing());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: CertificateRevocation = serde_json::from_value(body).map_err(|_| malformed())?;
        target
            .backend
            .execute(LearningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: LearningHttpCommand::RevokeCertificate {
                    certificate_id,
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn consume_benefit(
    State(state): State<Arc<LearningHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: BenefitConsumptionCommand =
            serde_json::from_value(body).map_err(|_| malformed())?;
        target
            .backend
            .execute(LearningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: LearningHttpCommand::ConsumeBenefit {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

// ---------------------------------------------------------------------------
// Exact Next path dispatch: `GET|POST .../learning` (the retained
// `products/learn` route). GET mirrors its `?id=` detail / bare workspace
// dispatch; POST mirrors the browser `entity` dispatch translated by the
// retained native-learning-command bridge into the subpath commands above.
// Workspace/detail purchase preflight and projection are fused in the
// owner reads (`learning_workspace`/`learning_detail`), and POST command
// purchase admission is fused in the owner commands; no SQL is duplicated
// here.
// ---------------------------------------------------------------------------

fn exact_query(request: &Request) -> Result<(Option<String>, bool), BusinessError> {
    let Some(query) = request.uri().query().filter(|value| !value.is_empty()) else {
        return Ok((None, false));
    };
    if query.chars().count() > 8192 {
        return Err(malformed());
    }
    let mut id = None;
    let mut personal = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            return Err(malformed());
        }
        let (key, value) = pair.split_once('=').ok_or_else(malformed)?;
        match key {
            "id" if id.is_none() => id = Some(percent_decode(value)?),
            "personal" if personal.is_none() => {
                personal = Some(match value {
                    "true" => true,
                    "false" => false,
                    _ => return Err(malformed()),
                });
            }
            _ => return Err(malformed()),
        }
    }
    Ok((
        id.filter(|value| !value.is_empty()),
        personal.unwrap_or(false),
    ))
}

fn route_string(value: &Value) -> Result<String, BusinessError> {
    let text = value.as_str().ok_or_else(malformed)?;
    let length = text.chars().count();
    if !(1..=200).contains(&length) {
        return Err(malformed());
    }
    Ok(text.to_owned())
}

fn route_text(value: &Value, maximum: usize) -> Result<String, BusinessError> {
    let text = value.as_str().ok_or_else(malformed)?;
    // Retained bridge rejects U+0000..U+001F and U+007F only; C1 controls pass.
    if trim_js(text).is_empty()
        || text.chars().count() > maximum
        || text.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}')
    {
        return Err(malformed());
    }
    Ok(text.to_owned())
}

fn route_integer(value: &Value, minimum: i64) -> Result<i64, BusinessError> {
    // Mirrors the retained bridge `Number.isSafeInteger` gate.
    let number = if let Some(number) = value.as_i64() {
        number
    } else if let Some(number) = value.as_f64().filter(|number| {
        number.is_finite()
            && number.fract() == 0.0
            && number.abs() <= MAX_SAFE_INTEGER as f64
    }) {
        number as i64
    } else {
        return Err(malformed());
    };
    if number < minimum || !(-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&number) {
        return Err(malformed());
    }
    Ok(number)
}

fn route_id(body: &Value) -> Result<Option<String>, BusinessError> {
    // Mirrors the retained bridge `optionalString`: only a JSON string
    // counts as an id, so absent/null/non-string ids dispatch to create.
    // A string id the subpath handlers would refuse (`valid_id`) is a
    // missing record here too, exactly as the native call sites 404.
    match body.get("id") {
        Some(Value::String(id)) => {
            if !valid_id(id) {
                return Err(missing());
            }
            Ok(Some(id.clone()))
        }
        _ => Ok(None),
    }
}

fn exact_command(body: &Value, key: String) -> Result<LearningHttpCommand, BusinessError> {
    let entity = body.get("entity").and_then(Value::as_str);
    let id = route_id(body)?;
    match entity {
        Some("course") => match id {
            None => Ok(LearningHttpCommand::CreateCourse {
                input: CourseRequest {
                    title: route_text(body.get("title").ok_or_else(malformed)?, 160)?,
                    description: route_text(body.get("description").ok_or_else(malformed)?, 3_000)?,
                    provider: route_text(body.get("provider").ok_or_else(malformed)?, 160)?,
                    duration_minutes: route_integer(
                        body.get("durationMinutes").ok_or_else(malformed)?,
                        1,
                    )?,
                    required_for: match body.get("requiredFor") {
                        Some(Value::String(text)) if !trim_js(text).is_empty() => {
                            Some(text.clone())
                        }
                        _ => None,
                    },
                },
                idempotency_key: key,
            }),
            Some(course_id) => {
                let action = match body.get("action").and_then(Value::as_str) {
                    Some("publish") => CourseAction::Publish,
                    Some("reject") => CourseAction::Reject,
                    Some("retire") => CourseAction::Retire,
                    _ => return Err(malformed()),
                };
                Ok(LearningHttpCommand::ChangeCourse {
                    course_id,
                    input: CourseChange {
                        action,
                        expected_version: route_integer(
                            body.get("expectedVersion").ok_or_else(malformed)?,
                            1,
                        )?,
                        reason: route_text(body.get("reason").ok_or_else(malformed)?, 3_000)?,
                    },
                    idempotency_key: key,
                })
            }
        },
        Some("certificate") => {
            let certificate_id = id.ok_or_else(malformed)?;
            Ok(LearningHttpCommand::RevokeCertificate {
                certificate_id,
                input: CertificateRevocation {
                    expected_assignment_version: route_integer(
                        body.get("expectedAssignmentVersion")
                            .ok_or_else(malformed)?,
                        1,
                    )?,
                    reason: route_text(body.get("reason").ok_or_else(malformed)?, 2_000)?,
                },
                idempotency_key: key,
            })
        }
        _ => match id {
            None => Ok(LearningHttpCommand::CreateAssignment {
                input: AssignmentRequest {
                    course_id: route_string(body.get("courseId").ok_or_else(malformed)?)?,
                    course_version: route_integer(
                        body.get("courseVersion").ok_or_else(malformed)?,
                        1,
                    )?,
                    learner_id: route_string(body.get("learnerId").ok_or_else(malformed)?)?,
                    due_date: route_string(body.get("dueDate").ok_or_else(malformed)?)?,
                    reason: route_text(body.get("reason").ok_or_else(malformed)?, 3_000)?,
                },
                idempotency_key: key,
            }),
            Some(assignment_id) => {
                let action = match body.get("action").and_then(Value::as_str) {
                    Some("start") => AssignmentAction::Start,
                    Some("complete") => AssignmentAction::Complete,
                    Some("waive") => AssignmentAction::Waive,
                    Some("cancel") => AssignmentAction::Cancel,
                    _ => return Err(malformed()),
                };
                let attachments = match body.get("attachmentSetIds") {
                    None => Vec::new(),
                    Some(Value::Array(items)) if items.len() <= 20 => items
                        .iter()
                        .map(|item| item.as_str().map(ToOwned::to_owned))
                        .collect::<Option<Vec<_>>>()
                        .ok_or_else(malformed)?,
                    Some(_) => return Err(malformed()),
                };
                let base = AssignmentChange {
                    action,
                    expected_version: route_integer(
                        body.get("expectedVersion").ok_or_else(malformed)?,
                        1,
                    )?,
                    reason: route_text(body.get("reason").ok_or_else(malformed)?, 3_000)?,
                    attendance: None,
                    score_bps: None,
                    evidence: None,
                    certificate_valid_from: None,
                    certificate_expires_on: None,
                    attachment_set_ids: attachments,
                };
                let input = if action == AssignmentAction::Complete {
                    AssignmentChange {
                        attendance: Some(match body.get("attendance").and_then(Value::as_str) {
                            Some("attended") => Attendance::Attended,
                            Some("absent") => Attendance::Absent,
                            _ => return Err(malformed()),
                        }),
                        score_bps: Some(route_integer(
                            body.get("scoreBps").ok_or_else(malformed)?,
                            0,
                        )?),
                        evidence: Some(route_text(
                            body.get("evidence").ok_or_else(malformed)?,
                            3_000,
                        )?),
                        certificate_valid_from: match body.get("certificateValidFrom") {
                            Some(Value::String(text)) => Some(text.clone()),
                            _ => None,
                        },
                        certificate_expires_on: match body.get("certificateExpiresOn") {
                            Some(Value::String(text)) => Some(text.clone()),
                            _ => None,
                        },
                        ..base
                    }
                } else {
                    base
                };
                Ok(LearningHttpCommand::ChangeAssignment {
                    assignment_id,
                    input,
                    idempotency_key: key,
                })
            }
        },
    }
}

async fn read_exact(
    State(state): State<Arc<LearningHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let (id, personal) = exact_query(&request)?;
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        let command = match id {
            Some(assignment_id) => {
                if !valid_id(&assignment_id) {
                    return Err(missing());
                }
                LearningHttpCommand::Detail { assignment_id }
            }
            None => LearningHttpCommand::Workspace { personal },
        };
        target
            .backend
            .execute(LearningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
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

async fn command_exact(
    State(state): State<Arc<LearningHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if unique_header(request.headers(), header::ORIGIN)?
            .is_some_and(|origin| origin != target.origin)
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "LEARNING_ORIGIN_FORBIDDEN",
                "Use the registered Holding origin.",
            ));
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let command = exact_command(&body, key)?;
        target
            .backend
            .execute(LearningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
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
    use super::*;

    #[test]
    fn route_integer_matches_retained_safe_integer_gate() {
        assert_eq!(route_integer(&serde_json::json!(90), 1).unwrap(), 90);
        assert_eq!(route_integer(&serde_json::json!(90.0), 1).unwrap(), 90);
        assert_eq!(route_integer(&serde_json::json!(0), 0).unwrap(), 0);
        assert_eq!(
            route_integer(&serde_json::json!(9_007_199_254_740_991_i64), 1).unwrap(),
            9_007_199_254_740_991
        );
        for invalid in [
            serde_json::json!(1.5),
            serde_json::json!(9_007_199_254_740_992_i64),
            serde_json::json!(-1),
            serde_json::json!("90"),
            serde_json::json!(null),
        ] {
            let error = route_integer(&invalid, 1).unwrap_err();
            assert_eq!(error.code, "LEARNING_REQUEST_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        assert_eq!(
            route_integer(&serde_json::json!(-1), 0).unwrap_err().code,
            "LEARNING_REQUEST_INVALID"
        );
    }

    #[test]
    fn route_text_bounds_count_unicode_scalars() {
        let thai = "ก".repeat(160);
        assert_eq!(route_text(&serde_json::json!(thai), 160).unwrap(), thai);
        let emoji = "😀".repeat(160);
        assert_eq!(route_text(&serde_json::json!(emoji), 160).unwrap(), emoji);
        assert_eq!(
            route_text(&serde_json::json!("😀".repeat(161)), 160)
                .unwrap_err()
                .code,
            "LEARNING_REQUEST_INVALID"
        );
        assert_eq!(
            route_string(&serde_json::json!("ก".repeat(200))).unwrap(),
            "ก".repeat(200)
        );
        assert!(route_string(&serde_json::json!("ก".repeat(201))).is_err());
    }

    #[test]
    fn route_text_matches_retained_control_set() {
        let accepted = serde_json::json!("Safe\u{85}equipment");
        assert_eq!(route_text(&accepted, 160).unwrap(), "Safe\u{85}equipment");
        for rejected in ["a\u{1f}b", "a\u{7f}b", "a\0b", "   "] {
            assert_eq!(
                route_text(&serde_json::json!(rejected), 160)
                    .unwrap_err()
                    .code,
                "LEARNING_REQUEST_INVALID"
            );
        }
    }

    #[test]
    fn executive_metric_range_requires_safe_integers() {
        let parse = |from: i64, to_exclusive: i64| {
            let input: ExecutiveMetricInput = serde_json::from_value(serde_json::json!({
                "metric": "learning-completions",
                "breakdown": "month",
                "from": from,
                "toExclusive": to_exclusive,
            }))
            .unwrap();
            input.command()
        };
        assert!(parse(0, 1).is_ok());
        assert!(parse(MAX_SAFE_INTEGER - 1, MAX_SAFE_INTEGER).is_ok());
        for (from, to_exclusive) in [
            (MAX_SAFE_INTEGER, MAX_SAFE_INTEGER + 1),
            (0, MAX_SAFE_INTEGER + 1),
            (-MAX_SAFE_INTEGER - 1, 0),
        ] {
            let error = parse(from, to_exclusive).unwrap_err();
            assert_eq!(error.code, "LEARNING_REQUEST_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }

    #[test]
    fn exact_assignment_null_attachments_fail_closed_like_retained_bridge() {
        let start = |extra: Value| {
            let mut body = serde_json::json!({
                "id": "learning-assignment-1",
                "action": "start",
                "expectedVersion": 1,
                "reason": "Learner started the course"
            });
            body.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            exact_command(&body, "learning-inline-pin-1".to_owned())
        };
        assert!(start(serde_json::json!({})).is_ok());
        assert!(start(serde_json::json!({"attachmentSetIds": []})).is_ok());
        let error = start(serde_json::json!({"attachmentSetIds": null})).unwrap_err();
        assert_eq!(error.code, "LEARNING_REQUEST_INVALID");
        assert_eq!(status(error.kind), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[test]
    fn missing_idempotency_key_pin() {
        let error = strict_key(&HeaderMap::new()).unwrap_err();
        assert_eq!(error.code, "COMMAND_KEY_REQUIRED");
        assert_eq!(status(error.kind), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[test]
    fn success_envelope_body_is_exact() {
        let reply = LearningHttpResponse {
            data: serde_json::json!({"id": "learning-assignment-1"}),
            context: serde_json::json!({"userId": "reviewer"}),
        };
        assert_eq!(
            serde_json::to_string(&reply.value()).unwrap(),
            r#"{"context":{"userId":"reviewer"},"data":{"id":"learning-assignment-1"}}"#
        );
    }

    #[tokio::test]
    async fn error_body_is_exact() {
        let response = error_response(malformed());
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
        assert_eq!(
            String::from_utf8(bytes.to_vec()).unwrap(),
            r#"{"error":{"code":"LEARNING_REQUEST_INVALID","message":"Review the Learning course, assignment or result."}}"#
        );
    }
    fn plan_actor(scheduled: &str) -> LearningRecordScopeActor {
        LearningRecordScopeActor {
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            assignment_id: "assignment-1".to_owned(),
            user_id: "user-1".to_owned(),
            role: "employee".to_owned(),
            permissions: vec!["records.read".to_owned()],
            modules: vec!["learning".to_owned()],
            history_courses: true,
            history_assignments: true,
            history_results: false,
            history_certificates: true,
            scheduled: scheduled.to_owned(),
        }
    }

    fn plan_scope_body(surface: &str, scheduled: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "sourceScope": {
                "surface": surface,
                "scheduled": scheduled,
                "actor": {
                    "companyId": "company-1",
                    "branchId": "branch-1",
                    "departmentId": null,
                    "assignmentId": "assignment-1",
                    "userId": "user-1",
                    "role": "employee",
                    "permissions": ["records.read"],
                    "modules": ["learning"],
                    "historyCourses": true,
                    "historyAssignments": true,
                    "historyResults": false,
                    "historyCertificates": true,
                },
            },
        }))
        .unwrap()
    }

    #[test]
    fn plans_source_scope_per_surface_with_ts_bind_order() {
        for (name, surface) in [
            ("records", LearningSourceScopeSurface::Records),
            ("staff", LearningSourceScopeSurface::Staff),
            ("inbox", LearningSourceScopeSurface::Inbox),
        ] {
            let (sql, binds) = learning_source_read_scope_for_surface(&plan_actor("TRUE"), surface);
            let reply = plan_read_body(&plan_scope_body(name, "TRUE")).expect("source scope plan");
            let statements = reply["statements"].as_array().expect("one statement");
            assert_eq!(statements.len(), 1, "{name}");
            assert_eq!(statements[0]["sql"], sql, "{name}");
            let expected: Vec<Value> = binds
                .iter()
                .map(|bind| match bind {
                    Some(text) => serde_json::json!(text),
                    None => Value::Null,
                })
                .collect();
            assert_eq!(statements[0]["values"], serde_json::json!(expected), "{name}");
            let values = statements[0]["values"].as_array().expect("binds");
            assert_eq!(values.len(), 9, "{name}");
            assert!(!values.contains(&serde_json::json!("company-1")), "{name}");
        }
    }

    #[test]
    fn rejects_malformed_source_scope_facts() {
        assert!(plan_read_body(&plan_scope_body("unknown", "TRUE")).is_err());
        let mutate = |change: &dyn Fn(&mut Value)| {
            let mut value: Value = serde_json::from_slice(&plan_scope_body("staff", "TRUE")).unwrap();
            change(&mut value);
            plan_read_body(&serde_json::to_vec(&value).unwrap()).is_err()
        };
        assert!(mutate(&|value| {
            value["sourceScope"]["actor"].as_object_mut().unwrap().remove("companyId");
        }));
        assert!(mutate(&|value| {
            value["sourceScope"]["actor"]["permissions"] = serde_json::json!([1]);
        }));
        assert!(mutate(&|value| {
            value["sourceScope"]["actor"]["modules"] = serde_json::json!("learning");
        }));
        assert!(mutate(&|value| {
            value["sourceScope"]["actor"]["historyCourses"] = serde_json::json!("true");
        }));
        assert!(mutate(&|value| {
            value["sourceScope"].as_object_mut().unwrap().remove("scheduled");
        }));
        assert!(mutate(&|value| {
            value["sourceScope"].as_object_mut().unwrap().remove("actor");
        }));
        assert!(plan_read_body(&plan_scope_body("staff", &"x".repeat(32769))).is_err());
        assert!(plan_read_body(&serde_json::to_vec(&serde_json::json!({"kind": "x"})).unwrap()).is_err());
        assert!(plan_read_body(b"{not-json").is_err());
    }

    #[test]
    fn plans_kind_bodies_by_prefix_with_bridge_bind_parity() {
        let body = |value: Value| serde_json::to_vec(&value).unwrap();
        let planned = |kind: &str, values: Value| {
            plan_read_body(&body(serde_json::json!({"kind": kind, "values": values})))
        };
        // Plain lock, read, guard and write kinds echo the registry sql.
        let reply = planned("learning_lock_benefit_eligibility_sources", serde_json::json!([]))
            .expect("plain lock plans");
        assert_eq!(
            reply["statements"][0]["sql"],
            crate::plan::native_plan_sql::statement(
                "learning_lock_benefit_eligibility_sources"
            )
            .unwrap()
        );
        assert_eq!(reply["statements"][0]["values"], serde_json::json!([]));
        let reply = planned(
            "learning_rd_benefit_eligibility_witness",
            serde_json::json!(["company-1", "election-1"]),
        )
        .expect("plain read plans");
        assert_eq!(reply["statements"][0]["values"], serde_json::json!(["company-1", "election-1"]));
        // Empty strings stay admitted on plain kinds, as the retired
        // TypeScript planned() admitted them (scheduled binds differ).
        assert!(planned(
            "learning_rd_benefit_eligibility_witness",
            serde_json::json!(["", "election-1"])
        )
        .is_ok());
        assert!(planned(
            "learning_guard_sensitive_attachment_course_version",
            serde_json::json!(["target-1", "company-1", 3])
        )
        .is_ok());
        assert!(planned(
            "learning_wr_sensitive_attachment_course_version",
            serde_json::json!([42, "target-1", 3])
        )
        .is_ok());
        // Scheduled kinds fail closed while the compiled artifact is
        // unbuilt; segment-template keys are not plan kinds.
        let scheduled_binds: Vec<Value> =
            (0..12).map(|_| serde_json::json!("v")).collect();
        assert!(planned(
            "learning_rd_people_evaluation_image_scheduled_built_permitted",
            Value::Array(scheduled_binds.clone())
        )
        .is_err());
        let mut eng_binds = scheduled_binds;
        eng_binds.push(serde_json::json!("segment"));
        assert!(planned(
            "learning_rd_people_evaluation_image_scheduled_eng_permitted",
            Value::Array(eng_binds)
        )
        .is_err());
        assert!(planned("learning_segment_people_evaluation_rollout_built", serde_json::json!([])).is_err());
        // Unknown kinds and hostile binds fail closed.
        assert!(planned("learning_rd_unknown", serde_json::json!([])).is_err());
        assert!(planned(
            "learning_rd_benefit_eligibility_witness",
            serde_json::json!(["company-1"])
        )
        .is_err());
        assert!(planned(
            "learning_rd_benefit_eligibility_witness",
            serde_json::json!(["company-1", -1])
        )
        .is_err());
        assert!(planned(
            "learning_rd_benefit_eligibility_witness",
            serde_json::json!(["company-1", 1.5])
        )
        .is_err());
        assert!(planned(
            "learning_rd_benefit_eligibility_witness",
            serde_json::json!(["company-1", true])
        )
        .is_err());
        assert!(plan_read_body(&body(serde_json::json!({"kind": "learning_rd_benefit_eligibility_witness"}))).is_err());
        assert!(plan_read_body(&body(serde_json::json!({"kind": 7, "values": []}))).is_err());
    }

    #[test]
    fn odd_scheduled_renders_false_literal_not_error() {
        let reply = plan_read_body(&plan_scope_body("inbox", "true")).expect("odd scheduled still plans");
        let sql = reply["statements"][0]["sql"].as_str().expect("sql");
        assert!(sql.ends_with("AND FALSE))"), "{sql}");
        assert!(!sql.contains("true"));
        let eng = "(SELECT (FALSE OR (EXISTS(SELECT 1))) FROM (SELECT learning_source.company_id::text company_id) engineering_subject)";
        let reply = plan_read_body(&plan_scope_body("inbox", eng)).expect("eng scheduled plans");
        assert!(reply["statements"][0]["sql"].as_str().expect("sql").contains(eng));
        let bogus = "(SELECT (FALSE OR (TRUE); DROP TABLE x) FROM (SELECT learning_source.company_id::text company_id) engineering_subject)";
        let reply = plan_read_body(&plan_scope_body("inbox", bogus)).expect("bogus scheduled still plans");
        assert!(reply["statements"][0]["sql"].as_str().expect("sql").ends_with("AND FALSE))"));
        let inner = "x".repeat(30_000);
        let eng_long = format!("(SELECT (FALSE OR ({inner})) FROM (SELECT learning_source.company_id::text company_id) engineering_subject)");
        assert!(eng_long.chars().count() <= 32768);
        let reply = plan_read_body(&plan_scope_body("inbox", &eng_long)).expect("max scheduled plans");
        let sql = reply["statements"][0]["sql"].as_str().expect("sql");
        assert!(sql.contains(&eng_long));
        assert!(sql.chars().count() <= 64_000);
    }

    struct StubBackend;

    impl LearningHttpBackend for StubBackend {
        fn execute<'a>(
            &'a self,
            _request: LearningHttpRequest<'a>,
        ) -> LearningHttpFuture<'a, LearningHttpResponse> {
            Box::pin(async move {
                Ok(LearningHttpResponse {
                    data: serde_json::json!({}),
                    context: serde_json::json!({}),
                })
            })
        }
    }

    struct PlanProbe {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        rows: Option<Value>,
        deny: bool,
    }

    impl LearningPlanExecutePort for PlanProbe {
        fn execute_plan<'a>(
            &'a self,
            request: LearningPlanExecuteRequest<'a>,
        ) -> LearningPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request.kind,
                    serde_json::to_string(request.values).unwrap()
                ));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                Ok(self.rows.clone().unwrap_or(Value::Null))
            })
        }

        fn execute_scope<'a>(
            &'a self,
            request: LearningPlanScopeRequest<'a>,
        ) -> LearningPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "scope:{}:{}:{}",
                    request.host,
                    request.surface,
                    serde_json::to_string(request.values).unwrap()
                ));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                Ok(self.rows.clone().unwrap_or(Value::Null))
            })
        }
    }

    fn plan_state(
        executor: Option<Arc<dyn LearningPlanExecutePort>>,
    ) -> Arc<LearningHttpState> {
        let target = LearningHttpTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend: Arc::new(StubBackend),
        };
        let mut targets = BTreeMap::new();
        targets.insert(
            (target.host.clone(), target.holding_slug.clone()),
            target,
        );
        Arc::new(LearningHttpState {
            targets,
            plan_executor: executor,
        })
    }

    fn post_plan(host: &str, body: &str) -> Request {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        Request::builder()
            .method("POST")
            .header("host", host)
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap()
    }

    async fn planned_with(
        state: Arc<LearningHttpState>,
        slug: &str,
        request: Request,
    ) -> (u16, Value) {
        let response = plan_read(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    fn make_probe(
        rows: Option<Value>,
        deny: bool,
    ) -> (Arc<PlanProbe>, Arc<std::sync::Mutex<Vec<String>>>) {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        (
            Arc::new(PlanProbe {
                seen: seen.clone(),
                rows,
                deny,
            }),
            seen,
        )
    }

    #[tokio::test]
    async fn executed_read_returns_rows_with_full_payload() {
        let rows = serde_json::json!([{"image": "{\"id\":\"election-1\"}", "company_id": "company-1"}]);
        let (probe, seen) = make_probe(Some(rows.clone()), false);
        let state = plan_state(Some(probe));
        let body = r#"{"kind":"learning_rd_benefit_eligibility_witness","values":["company-1","election-1"]}"#;
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", body),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["rows"], rows);
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            crate::plan::native_plan_sql::statement(
                "learning_rd_benefit_eligibility_witness"
            )
            .unwrap()
        );
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["company-1", "election-1"])
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test:acme:learning_rd_benefit_eligibility_witness:[\"company-1\",\"election-1\"]"]
        );
        assert!(learning_http_router_with_plan_executor(
            vec![LearningHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend: Arc::new(StubBackend),
            }],
            Some(Arc::new(PlanProbe {
                seen: Arc::new(std::sync::Mutex::new(Vec::new())),
                rows: None,
                deny: false,
            })),
        )
        .is_ok());
    }

    #[tokio::test]
    async fn locks_guards_writes_and_source_scope_execute_with_rows() {
        let rows = serde_json::json!([{"id": "x"}]);
        let (probe, seen) = make_probe(Some(rows.clone()), false);
        let state = plan_state(Some(probe));
        for body in [
            r#"{"kind":"learning_lock_benefit_eligibility_sources","values":[]}"#,
            r#"{"kind":"learning_guard_sensitive_attachment_course_version","values":["target-1","company-1",3]}"#,
            r#"{"kind":"learning_wr_sensitive_attachment_course_version","values":[42,"target-1",3]}"#,
        ] {
            let (status, payload) = planned_with(
                state.clone(),
                "acme",
                post_plan("acme.example.test", body),
            )
            .await;
            assert_eq!(status, 200, "{body}: {payload}");
            assert!(payload["data"]["statements"][0]["sql"].is_string(), "{body}");
            assert_eq!(payload["data"]["rows"], rows, "{body}");
        }
        let scope_body = String::from_utf8(plan_scope_body("staff", "TRUE")).unwrap();
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", &scope_body),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert!(payload["data"]["statements"][0]["sql"].is_string());
        assert_eq!(payload["data"]["rows"], rows);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 4, "{seen:?}");
        assert!(seen[0].contains("learning_lock_benefit_eligibility_sources"), "{seen:?}");
        assert!(seen[1].contains("learning_guard_sensitive_attachment_course_version"), "{seen:?}");
        assert!(seen[2].contains("learning_wr_sensitive_attachment_course_version"), "{seen:?}");
        assert!(seen[3].starts_with("scope:acme.example.test:staff:"), "{seen:?}");
    }

    #[test]
    fn exact_command_carries_attachment_ids_into_complete_and_waive() {
        let complete = exact_command(
            &serde_json::json!({
                "id": "learning-assignment-1",
                "action": "complete",
                "expectedVersion": 2,
                "reason": "Course and assessment completed",
                "attendance": "attended",
                "scoreBps": 9500,
                "evidence": "Provider result and practical check",
                "attachmentSetIds": ["learning-file-set-1", "learning-file-set-2"]
            }),
            "learning-inline-pin-1".to_owned(),
        )
        .unwrap();
        match complete {
            LearningHttpCommand::ChangeAssignment { input, .. } => {
                assert_eq!(input.attachment_set_ids, ["learning-file-set-1", "learning-file-set-2"]);
            }
            other => panic!("expected assignment change, got {other:?}"),
        }
        let waive = exact_command(
            &serde_json::json!({
                "id": "learning-assignment-1",
                "action": "waive",
                "expectedVersion": 2,
                "reason": "Equivalent external certification verified",
                "attachmentSetIds": ["learning-file-set-1"]
            }),
            "learning-inline-pin-1".to_owned(),
        )
        .unwrap();
        match waive {
            LearningHttpCommand::ChangeAssignment { input, .. } => {
                assert_eq!(input.attachment_set_ids, ["learning-file-set-1"]);
            }
            other => panic!("expected assignment change, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn executor_absent_keeps_statement_only() {
        let state = plan_state(None);
        let body = r#"{"kind":"learning_rd_benefit_eligibility_witness","values":["company-1","election-1"]}"#;
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", body),
        )
        .await;
        assert_eq!(status, 200);
        assert!(payload["data"].get("rows").is_none());
        assert!(payload["data"]["statements"][0]["sql"].is_string());
    }

    #[tokio::test]
    async fn authorization_gates_precede_execution() {
        let (probe, seen) = make_probe(Some(serde_json::json!([{"id": "x"}])), false);
        let state = plan_state(Some(probe));
        let body = r#"{"kind":"learning_rd_benefit_eligibility_witness","values":["company-1","election-1"]}"#;
        let (status, _) = planned_with(
            state.clone(),
            "acme",
            post_plan("other.example.test", body),
        )
        .await;
        assert_eq!(status, 404);
        let (status, _) = planned_with(
            state.clone(),
            "northstar",
            post_plan("acme.example.test", body),
        )
        .await;
        assert_eq!(status, 404);
        let (status, _) = planned_with(
            state,
            "acme",
            post_plan(
                "acme.example.test",
                r#"{"kind":"learning_rd_unknown","values":[]}"#,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn executor_denial_and_invalid_rows_fail_closed() {
        let body = r#"{"kind":"learning_rd_benefit_eligibility_witness","values":["company-1","election-1"]}"#;
        let (probe, _) = make_probe(None, true);
        let (status, payload) = planned_with(
            plan_state(Some(probe)),
            "acme",
            post_plan("acme.example.test", body),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert!(payload["data"].get("rows").is_none());
        let (probe, _) = make_probe(Some(serde_json::json!([1, 2])), false);
        let (status, payload) = planned_with(
            plan_state(Some(probe)),
            "acme",
            post_plan("acme.example.test", body),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(payload["error"]["code"], "LEARNING_PLAN_EXECUTE_UNAVAILABLE");
        let oversized = Value::Array(vec![serde_json::json!({"id": 1}); MAX_ROWS + 1]);
        let (probe, _) = make_probe(Some(oversized), false);
        let (status, payload) = planned_with(
            plan_state(Some(probe)),
            "acme",
            post_plan("acme.example.test", body),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(payload["error"]["code"], "LEARNING_PLAN_EXECUTE_UNAVAILABLE");
    }

    #[test]
    fn scalar_bounds_count_unicode_scalars_in_plan_binds() {
        let thai = "ก".repeat(1_000_000);
        let body = serde_json::to_vec(&serde_json::json!({
            "kind": "learning_rd_benefit_eligibility_witness",
            "values": [thai, "election-1"]
        }))
        .unwrap();
        assert!(plan_read_body(&body).is_ok());
        let too_long = "ก".repeat(1_000_001);
        let body = serde_json::to_vec(&serde_json::json!({
            "kind": "learning_rd_benefit_eligibility_witness",
            "values": [too_long, "election-1"]
        }))
        .unwrap();
        assert!(plan_read_body(&body).is_err());
    }
}
