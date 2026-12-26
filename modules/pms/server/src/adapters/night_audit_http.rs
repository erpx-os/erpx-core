//! Native PMS day-close (night audit) command HTTP ingress.
//!
//! Transport facts only: exact registered Host/Holding target, Origin,
//! Idempotency-Key, bounded JSON body and a bounded work-context selection.
//! Account session resolution, current IAM/assignment authority, the
//! serializable owner unit and the PMS night-audit actor remain composition
//! responsibilities behind [`PmsNightAuditHttpBackend`]. None of the context
//! values below are trusted as authority; composition must resolve and
//! compare them with the retained session before it builds a
//! [`crate::domain::night_audit::PmsNightAuditActor`].
//!
//! `night.step` is worker-only and is never minted here: the ingress decodes
//! a step-shaped body with `worker: false` and lets the application reject
//! it with `PMS_WORKER_ONLY` (403), preserving the retained code.
use crate::domain::night_audit::{
    PmsNightAuditCommand, PmsNightAuditOperation, invalid as night_audit_invalid,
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

pub type PmsNightAuditHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Selected work context supplied with the command. These are selectors for
/// composition to resolve against the retained Account session; they are not a
/// proof of authority, a staff label or a Company grant.
#[derive(Clone, Debug)]
pub struct PmsNightAuditHttpContext {
    pub company_id: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub assignment_id: String,
    pub revision: i64,
    pub assignment_version: i64,
}

pub struct PmsNightAuditHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub context: PmsNightAuditHttpContext,
    pub key: CommandKey,
    pub command: PmsNightAuditCommand,
}

#[derive(Clone, Debug)]
pub struct PmsNightAuditHttpResponse {
    /// Owner command result. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}
impl PmsNightAuditHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait PmsNightAuditHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: PmsNightAuditHttpCommandRequest<'a>,
    ) -> PmsNightAuditHttpFuture<'a, PmsNightAuditHttpResponse>;
}

pub struct PmsNightAuditHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn PmsNightAuditHttpBackend>,
}

struct PmsNightAuditHttpState {
    targets: BTreeMap<(String, String), PmsNightAuditHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    night_audit_invalid()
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
    state: &'a PmsNightAuditHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PmsNightAuditHttpTarget, BusinessError> {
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
) -> Result<PmsNightAuditHttpContext, BusinessError> {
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
    Ok(PmsNightAuditHttpContext {
        company_id: company_id.as_str().to_owned(),
        branch_slug,
        department_slug,
        assignment_id: assignment_id.as_str().to_owned(),
        revision,
        assignment_version,
    })
}

fn command_origin(
    target: &PmsNightAuditHttpTarget,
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
        return Err(night_audit_invalid());
    }
    Ok(())
}

async fn command_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| {
            BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller day-close request.")
        })?;
    if bytes.is_empty() {
        return Err(night_audit_invalid());
    }
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| night_audit_invalid())?;
    if !value.is_object() {
        return Err(night_audit_invalid());
    }
    Ok(value)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StartBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    /// Optional pass-through: a missing or stale version is the domain
    /// `PMS_VERSION_CONFLICT` (409), not a transport 422.
    #[serde(default)]
    expected_version: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResumeBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    #[serde(default)]
    expected_version: Option<i64>,
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StepBody {
    /// Peeked before decoding this shape; kept so unknown-field
    /// rejection still sees the retained `operation` member.
    #[allow(dead_code)]
    operation: String,
    property_id: String,
    #[serde(default)]
    expected_version: Option<i64>,
    id: String,
}

fn decode_command(value: serde_json::Value) -> Result<PmsNightAuditCommand, BusinessError> {
    let operation = value
        .get("operation")
        .and_then(serde_json::Value::as_str)
        .and_then(PmsNightAuditOperation::parse)
        .ok_or_else(night_audit_invalid)?;
    // The ingress never mints worker authority: `night.step` decodes here
    // with `worker: false` and the application rejects it (`PMS_WORKER_ONLY`).
    let command = match operation {
        PmsNightAuditOperation::Start => {
            let body: StartBody =
                serde_json::from_value(value).map_err(|_| night_audit_invalid())?;
            PmsNightAuditCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                night_id: None,
                worker: false,
            }
        }
        PmsNightAuditOperation::Resume => {
            let body: ResumeBody =
                serde_json::from_value(value).map_err(|_| night_audit_invalid())?;
            PmsNightAuditCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                night_id: Some(body.id),
                worker: false,
            }
        }
        PmsNightAuditOperation::Step => {
            let body: StepBody =
                serde_json::from_value(value).map_err(|_| night_audit_invalid())?;
            PmsNightAuditCommand {
                operation,
                property_id: body.property_id,
                expected_version: body.expected_version,
                night_id: Some(body.id),
                worker: false,
            }
        }
    };
    command.validate()?;
    Ok(command)
}

pub fn pms_night_audit_router(
    targets: Vec<PmsNightAuditHttpTarget>,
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
                "PMS_NIGHT_AUDIT_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "PMS_NIGHT_AUDIT_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/pms/night-audit",
            post(command),
        )
        .with_state(Arc::new(PmsNightAuditHttpState {
            targets: configured,
        })))
}

async fn command(
    State(state): State<Arc<PmsNightAuditHttpState>>,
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
            .command(PmsNightAuditHttpCommandRequest {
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

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::Mutex;

    #[derive(Clone)]
    struct Captured {
        command: PmsNightAuditCommand,
        context: PmsNightAuditHttpContext,
    }

    /// Capturing fake backend. `night.step` mirrors the application
    /// `PMS_WORKER_ONLY` rejection; a version other than the happy `7`
    /// mirrors the domain `PMS_VERSION_CONFLICT`.
    #[derive(Clone, Default)]
    struct Fake {
        captured: Arc<Mutex<Option<Captured>>>,
    }

    impl PmsNightAuditHttpBackend for Fake {
        fn command<'a>(
            &'a self,
            request: PmsNightAuditHttpCommandRequest<'a>,
        ) -> PmsNightAuditHttpFuture<'a, PmsNightAuditHttpResponse> {
            let captured = self.captured.clone();
            let command = request.command.clone();
            let context = request.context.clone();
            Box::pin(async move {
                let id = command
                    .night_id
                    .clone()
                    .unwrap_or_else(|| "night-1".to_owned());
                *captured.lock().unwrap() = Some(Captured {
                    command: command.clone(),
                    context: context.clone(),
                });
                if command.operation == PmsNightAuditOperation::Step {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PMS_WORKER_ONLY",
                        "This command is only used by day-close work",
                    ));
                }
                if command.expected_version != Some(7) {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "PMS_VERSION_CONFLICT",
                        "Hotel data changed. Load the latest version and review again.",
                    ));
                }
                Ok(PmsNightAuditHttpResponse {
                    data: serde_json::json!({
                        "id": id,
                        "propertyId": command.property_id,
                        "version": 8,
                    }),
                    context: serde_json::json!({"companyId": context.company_id}),
                })
            })
        }
    }

    fn state(backend: Arc<dyn PmsNightAuditHttpBackend>) -> Arc<PmsNightAuditHttpState> {
        Arc::new(PmsNightAuditHttpState {
            targets: BTreeMap::from([(
                ("acme.jesadakorn.com".to_owned(), "acme".to_owned()),
                PmsNightAuditHttpTarget {
                    host: "acme.jesadakorn.com".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.jesadakorn.com".into(),
                    backend,
                },
            )]),
        })
    }

    fn happy_headers() -> Vec<(&'static str, String)> {
        vec![
            ("host", "acme.jesadakorn.com".into()),
            ("origin", "https://acme.jesadakorn.com".into()),
            ("idempotency-key", "night-audit-0001".into()),
            ("content-type", "application/json".into()),
            ("x-erpx-context-company", "company".into()),
            ("x-erpx-context-revision", "1".into()),
            ("x-erpx-context-assignment", "assignment-1".into()),
            ("x-erpx-context-assignment-version", "1".into()),
        ]
    }

    fn without(headers: Vec<(&'static str, String)>, name: &str) -> Vec<(&'static str, String)> {
        headers
            .into_iter()
            .filter(|(key, _)| *key != name)
            .collect()
    }

    async fn call(
        state: Arc<PmsNightAuditHttpState>,
        slug: &str,
        uri: &str,
        body: Vec<u8>,
        headers: Vec<(&'static str, String)>,
    ) -> Response {
        let mut builder = Request::builder().uri(uri);
        for (name, value) in headers {
            builder = builder.header(name, value);
        }
        command(
            State(state),
            Path(slug.to_owned()),
            builder.body(Body::from(body)).unwrap(),
        )
        .await
    }

    async fn error_code(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let body = to_bytes(response.into_body(), 8192).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        (
            status,
            value["error"]["code"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        )
    }

    const URI: &str = "/api/v1/holdings/acme/pms/night-audit";
    const START: &str = r#"{"operation":"night.start","propertyId":"prop-1","expectedVersion":7}"#;

    fn setup() -> (Arc<PmsNightAuditHttpState>, Arc<Mutex<Option<Captured>>>) {
        let fake = Fake::default();
        let captured = fake.captured.clone();
        (state(Arc::new(fake)), captured)
    }

    fn target(backend: Arc<dyn PmsNightAuditHttpBackend>) -> PmsNightAuditHttpTarget {
        PmsNightAuditHttpTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend,
        }
    }

    #[test]
    fn rejects_invalid_target_configuration() {
        let backend: Arc<dyn PmsNightAuditHttpBackend> = Arc::new(Fake::default());
        // No targets: fail closed at construction instead of mounting a
        // router that answers every request with `NOT_FOUND`.
        assert_eq!(
            pms_night_audit_router(vec![]).unwrap_err().code,
            "PMS_NIGHT_AUDIT_CONFIGURATION_INVALID"
        );
        // Duplicate (host, slug).
        assert_eq!(
            pms_night_audit_router(vec![target(backend.clone()), target(backend.clone()),])
                .unwrap_err()
                .code,
            "PMS_NIGHT_AUDIT_CONFIGURATION_INVALID"
        );
        // Bad origin.
        let mut bad = target(backend.clone());
        bad.origin = "http://acme.jesadakorn.com".into();
        assert_eq!(
            pms_night_audit_router(vec![bad]).unwrap_err().code,
            "PMS_NIGHT_AUDIT_CONFIGURATION_INVALID"
        );
        // Empty host.
        let mut bad = target(backend.clone());
        bad.host = String::new();
        assert_eq!(
            pms_night_audit_router(vec![bad]).unwrap_err().code,
            "PMS_NIGHT_AUDIT_CONFIGURATION_INVALID"
        );
        assert!(pms_night_audit_router(vec![target(backend)]).is_ok());
    }

    #[tokio::test]
    async fn foreign_host_and_slug_are_not_found() {
        let (state, _) = setup();
        let mut headers = without(happy_headers(), "host");
        headers.push(("host", "attacker.example.test".into()));
        assert_eq!(
            error_code(call(state.clone(), "acme", URI, START.into(), headers).await).await,
            (StatusCode::NOT_FOUND, "NOT_FOUND".to_owned())
        );
        assert_eq!(
            error_code(call(state, "other", URI, START.into(), happy_headers()).await).await,
            (StatusCode::NOT_FOUND, "NOT_FOUND".to_owned())
        );
    }

    #[tokio::test]
    async fn duplicate_host_header_is_rejected() {
        let (state, _) = setup();
        let mut headers = happy_headers();
        headers.push(("host", "acme.jesadakorn.com".into()));
        let (status, code) =
            error_code(call(state, "acme", URI, START.into(), headers).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(code, "PMS_NIGHT_AUDIT_REQUEST_INVALID");
    }

    #[tokio::test]
    async fn missing_and_wrong_origin_are_forbidden() {
        let (state, _) = setup();
        assert_eq!(
            error_code(
                call(
                    state.clone(),
                    "acme",
                    URI,
                    START.into(),
                    without(happy_headers(), "origin"),
                )
                .await,
            )
            .await,
            (StatusCode::FORBIDDEN, "ORIGIN_FORBIDDEN".to_owned())
        );
        let mut headers = without(happy_headers(), "origin");
        headers.push(("origin", "https://attacker.example.test".into()));
        assert_eq!(
            error_code(call(state, "acme", URI, START.into(), headers).await).await,
            (StatusCode::FORBIDDEN, "ORIGIN_FORBIDDEN".to_owned())
        );
    }

    #[tokio::test]
    async fn missing_and_duplicate_idempotency_key_are_rejected() {
        let (state, _) = setup();
        assert_eq!(
            error_code(
                call(
                    state.clone(),
                    "acme",
                    URI,
                    START.into(),
                    without(happy_headers(), "idempotency-key"),
                )
                .await,
            )
            .await,
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "COMMAND_KEY_REQUIRED".to_owned()
            )
        );
        let mut headers = happy_headers();
        headers.push(("idempotency-key", "night-audit-0002".into()));
        assert_eq!(
            error_code(call(state, "acme", URI, START.into(), headers).await).await,
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "PMS_NIGHT_AUDIT_REQUEST_INVALID".to_owned()
            )
        );
    }

    #[tokio::test]
    async fn non_json_empty_non_object_and_oversized_bodies_are_rejected() {
        let (state, _) = setup();
        // Non-JSON content type.
        let mut headers = without(happy_headers(), "content-type");
        headers.push(("content-type", "text/plain".into()));
        assert_eq!(
            error_code(call(state.clone(), "acme", URI, START.into(), headers).await)
                .await
                .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        // Empty body.
        assert_eq!(
            error_code(call(state.clone(), "acme", URI, Vec::new(), happy_headers()).await)
                .await
                .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        // Non-object body.
        assert_eq!(
            error_code(call(state.clone(), "acme", URI, b"[1]".to_vec(), happy_headers()).await)
                .await,
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "PMS_NIGHT_AUDIT_REQUEST_INVALID".to_owned()
            )
        );
        // Body over the 16 KiB limit.
        let mut big = START.as_bytes().to_vec();
        big.resize(16 * 1024 + 1, b' ');
        assert_eq!(
            error_code(call(state, "acme", URI, big, happy_headers()).await).await,
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "BODY_TOO_LARGE".to_owned()
            )
        );
    }

    #[tokio::test]
    async fn unknown_operation_and_unknown_fields_are_rejected() {
        let (state, _) = setup();
        for body in [
            r#"{"operation":"night.unknown","propertyId":"prop-1","expectedVersion":7}"#,
            // Generic-envelope `input` is a strict-decode 422 (divergence D3).
            r#"{"operation":"night.start","propertyId":"prop-1","expectedVersion":7,"input":{}}"#,
            r#"{"operation":"night.start","propertyId":"prop-1","expectedVersion":7,"attachmentSetIds":[]}"#,
            // `id` on start is unknown.
            r#"{"operation":"night.start","propertyId":"prop-1","expectedVersion":7,"id":"night-9"}"#,
            // No `worker` body field exists.
            r#"{"operation":"night.resume","propertyId":"prop-1","expectedVersion":7,"id":"night-9","worker":true}"#,
            // Resume without `id`.
            r#"{"operation":"night.resume","propertyId":"prop-1","expectedVersion":7}"#,
        ] {
            assert_eq!(
                error_code(call(state.clone(), "acme", URI, body.into(), happy_headers()).await,)
                    .await,
                (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "PMS_NIGHT_AUDIT_REQUEST_INVALID".to_owned()
                ),
                "body: {body}"
            );
        }
    }

    #[tokio::test]
    async fn invalid_command_shape_is_rejected_before_backend() {
        let (state, captured) = setup();
        for body in [
            // expectedVersion must be >= 1 when present (domain validate).
            r#"{"operation":"night.start","propertyId":"prop-1","expectedVersion":0}"#,
            r#"{"operation":"night.start","propertyId":"","expectedVersion":7}"#,
        ] {
            assert_eq!(
                error_code(call(state.clone(), "acme", URI, body.into(), happy_headers()).await,)
                    .await
                    .0,
                StatusCode::UNPROCESSABLE_ENTITY,
                "body: {body}"
            );
        }
        assert!(captured.lock().unwrap().is_none());
    }

    #[tokio::test]
    async fn happy_start_reaches_backend_with_selectors() {
        let (state, captured) = setup();
        let uri = format!("{URI}?branch=main");
        let response = call(state, "acme", &uri, START.into(), happy_headers()).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let body = to_bytes(response.into_body(), 8192).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["data"]["id"], "night-1");
        assert_eq!(value["data"]["propertyId"], "prop-1");
        assert_eq!(value["data"]["version"], 8);
        assert_eq!(value["context"]["companyId"], "company");
        let captured = captured.lock().unwrap().clone().expect("backend called");
        assert_eq!(captured.command.operation, PmsNightAuditOperation::Start);
        assert_eq!(captured.command.property_id, "prop-1");
        assert_eq!(captured.command.expected_version, Some(7));
        assert_eq!(captured.command.night_id, None);
        assert!(!captured.command.worker);
        assert_eq!(captured.context.company_id, "company");
        assert_eq!(captured.context.branch_slug.as_deref(), Some("main"));
        assert_eq!(captured.context.department_slug, None);
        assert_eq!(captured.context.assignment_id, "assignment-1");
        assert_eq!(captured.context.revision, 1);
        assert_eq!(captured.context.assignment_version, 1);
    }

    #[tokio::test]
    async fn happy_resume_maps_id_to_night_id() {
        let (state, captured) = setup();
        let body = r#"{"operation":"night.resume","propertyId":"prop-1","expectedVersion":7,"id":"night-9"}"#;
        let response = call(state, "acme", URI, body.into(), happy_headers()).await;
        assert_eq!(response.status(), StatusCode::OK);
        let captured = captured.lock().unwrap().clone().expect("backend called");
        assert_eq!(captured.command.operation, PmsNightAuditOperation::Resume);
        assert_eq!(captured.command.night_id.as_deref(), Some("night-9"));
        assert_eq!(captured.command.expected_version, Some(7));
        assert!(!captured.command.worker);
    }

    #[tokio::test]
    async fn step_decodes_then_application_rejects_worker_only() {
        let (state, captured) = setup();
        let body = r#"{"operation":"night.step","propertyId":"prop-1","expectedVersion":7,"id":"night-9"}"#;
        assert_eq!(
            error_code(call(state, "acme", URI, body.into(), happy_headers()).await).await,
            (StatusCode::FORBIDDEN, "PMS_WORKER_ONLY".to_owned())
        );
        // Decoded and handed to the backend (not an ingress 422): the
        // worker flag stays false so the application raises the retained 403.
        let captured = captured.lock().unwrap().clone().expect("backend called");
        assert_eq!(captured.command.operation, PmsNightAuditOperation::Step);
        assert_eq!(captured.command.night_id.as_deref(), Some("night-9"));
        assert!(!captured.command.worker);
    }

    #[tokio::test]
    async fn missing_or_stale_expected_version_passes_through_to_conflict() {
        let (state, _) = setup();
        // Missing `expectedVersion` decodes as `None` and reaches the domain
        // version assert (409), never a transport 422.
        let missing = r#"{"operation":"night.start","propertyId":"prop-1"}"#;
        assert_eq!(
            error_code(call(state.clone(), "acme", URI, missing.into(), happy_headers()).await,)
                .await,
            (StatusCode::CONFLICT, "PMS_VERSION_CONFLICT".to_owned())
        );
        let stale = r#"{"operation":"night.start","propertyId":"prop-1","expectedVersion":999}"#;
        assert_eq!(
            error_code(call(state, "acme", URI, stale.into(), happy_headers()).await).await,
            (StatusCode::CONFLICT, "PMS_VERSION_CONFLICT".to_owned())
        );
    }

    #[tokio::test]
    async fn duplicate_and_unknown_query_selectors_are_rejected() {
        let (state, _) = setup();
        for uri in [format!("{URI}?branch=a&branch=b"), format!("{URI}?bogus=x")] {
            assert_eq!(
                error_code(call(state.clone(), "acme", &uri, START.into(), happy_headers()).await,)
                    .await
                    .0,
                StatusCode::UNPROCESSABLE_ENTITY,
                "uri: {uri}"
            );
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
        assert_eq!(conflict.code, "PMS_NIGHT_AUDIT_REQUEST_INVALID");
    }

    #[tokio::test]
    async fn workspace_branch_headers_reach_backend_and_conflicts_are_rejected() {
        let (state, captured) = setup();
        let mut headers = happy_headers();
        headers.push(("x-erpx-workspace-branch", "main".into()));
        headers.push(("x-erpx-workspace-department", "front-office".into()));
        let response = call(state.clone(), "acme", URI, START.into(), headers).await;
        assert_eq!(response.status(), StatusCode::OK);
        let captured = captured.lock().unwrap().clone().expect("backend called");
        assert_eq!(captured.context.branch_slug.as_deref(), Some("main"));
        assert_eq!(
            captured.context.department_slug.as_deref(),
            Some("front-office")
        );
        let mut headers = happy_headers();
        headers.push(("x-erpx-workspace-branch", "other".into()));
        let (status, code) = error_code(
            call(
                state,
                "acme",
                &format!("{URI}?branch=main"),
                START.into(),
                headers,
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(code, "PMS_NIGHT_AUDIT_REQUEST_INVALID");
    }

    async fn raw_request(port: u16, raw: &str) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut buffer = Vec::new();
        stream.read_to_end(&mut buffer).await.unwrap();
        let text = String::from_utf8(buffer).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").expect("http response head");
        let status: u16 = head
            .split_whitespace()
            .nth(1)
            .expect("status code")
            .parse()
            .unwrap();
        (status, head.to_owned(), body.to_owned())
    }

    fn raw_post(path: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\n\
             Host: acme.jesadakorn.com\r\n\
             Origin: https://acme.jesadakorn.com\r\n\
             Idempotency-Key: night-audit-0001\r\n\
             Content-Type: application/json\r\n\
             x-erpx-context-company: company\r\n\
             x-erpx-context-revision: 1\r\n\
             x-erpx-context-assignment: assignment-1\r\n\
             x-erpx-context-assignment-version: 1\r\n\
             Content-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        )
    }

    /// The mounted router itself (not only the handler) serves the exact
    /// POST route and keeps the method, path and Holding guards.
    #[tokio::test]
    async fn router_dispatch_serves_night_audit_with_guards() {
        use erpx_platform_runtime_server::public::http_support::serve;
        let fake = Fake::default();
        let captured = fake.captured.clone();
        let router = pms_night_audit_router(vec![target(Arc::new(fake))]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        // Happy start reaches the backend through routing, with headers.
        let (status, head, body) =
            raw_request(port, &raw_post(&format!("{URI}?branch=main"), START)).await;
        assert_eq!(status, 200);
        assert!(
            head.to_ascii_lowercase()
                .contains("cache-control: private, no-store"),
            "head: {head}"
        );
        let value: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["data"]["id"], "night-1");
        assert_eq!(value["data"]["propertyId"], "prop-1");
        assert_eq!(value["context"]["companyId"], "company");
        let seen = captured.lock().unwrap().clone().expect("backend called");
        assert_eq!(seen.command.operation, PmsNightAuditOperation::Start);
        assert_eq!(seen.context.branch_slug.as_deref(), Some("main"));
        // `night.step` decodes through the router, then the application
        // guard rejects it worker-only.
        let step = r#"{"operation":"night.step","propertyId":"prop-1","expectedVersion":7,"id":"night-9"}"#;
        let (status, _, body) = raw_request(port, &raw_post(URI, step)).await;
        assert_eq!(status, 403);
        assert!(body.contains("PMS_WORKER_ONLY"), "body: {body}");
        // POST-only route: GET is a routing 405 with an empty body.
        let (status, _, body) = raw_request(
            port,
            &format!(
                "GET {URI} HTTP/1.1\r\nHost: acme.jesadakorn.com\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(status, 405);
        assert_eq!(body, "");
        // Unknown subpath is a routing 404 with an empty body.
        let (status, _, body) = raw_request(port, &raw_post(&format!("{URI}/extra"), START)).await;
        assert_eq!(status, 404);
        assert_eq!(body, "");
        // Foreign Holding slug reaches the handler guard: JSON `NOT_FOUND`.
        let (status, _, body) = raw_request(
            port,
            &raw_post("/api/v1/holdings/other/pms/night-audit", START),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert!(body.contains("NOT_FOUND"), "body: {body}");
    }
}

// ── Bare workspace-path decode (`POST /pms` + front catch-all) ──────────────
// Mirrors `decode_cashier_command`: root `{operation, propertyId,
// expectedVersion, input}` nested layout AND flat root layout, unknown
// fields fail closed with the family invalid code. This family differs
// from cashier in that `expectedVersion` is optional at the root (the
// retained `commandSchema` makes it optional and a missing/stale version
// is the domain `PMS_VERSION_CONFLICT`, not a transport 422). Bare wire
// fields follow the retained TS engine inputs: `night.start` takes no
// input fields (the engine ignores its input; the decoder stays strict
// and requires an empty input object) and `night.resume` takes the
// `{id}` ref. `night.step` is worker-only and is rejected here; the
// durable worker mints it through its own entry.

fn bare_req_str(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<String, BusinessError> {
    object
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(night_audit_invalid)
}

fn bare_opt_int(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<Option<i64>, BusinessError> {
    match object.get(key) {
        None => Ok(None),
        Some(value) => value.as_i64().map(Some).ok_or_else(night_audit_invalid),
    }
}

fn bare_strict_keys(
    object: &serde_json::Map<String, serde_json::Value>,
    allowed: &[&str],
) -> Result<(), BusinessError> {
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(night_audit_invalid());
    }
    Ok(())
}

const BARE_ENVELOPE: [&str; 4] = ["operation", "propertyId", "expectedVersion", "input"];

/// Decode one bare `night.start`/`night.resume` command body.
pub fn decode_night_audit_command(
    value: serde_json::Value,
) -> Result<PmsNightAuditCommand, BusinessError> {
    let root = value.as_object().ok_or_else(night_audit_invalid)?;
    let operation = PmsNightAuditOperation::parse(
        root.get("operation")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(night_audit_invalid)?,
    )
    .ok_or_else(night_audit_invalid)?;
    if operation == PmsNightAuditOperation::Step {
        return Err(night_audit_invalid());
    }
    let property_id = bare_req_str(root, "propertyId")?;
    let expected_version = bare_opt_int(root, "expectedVersion")?;
    let (input, flat) = match root.get("input") {
        Some(value) => (value.as_object().ok_or_else(night_audit_invalid)?, false),
        None => (root, true),
    };
    let (night_id, allowed): (Option<String>, &[&str]) = match operation {
        PmsNightAuditOperation::Start => (None, &[][..]),
        PmsNightAuditOperation::Resume => (Some(bare_req_str(input, "id")?), &["id"][..]),
        PmsNightAuditOperation::Step => unreachable!("step rejected above"),
    };
    if flat {
        let mut root_allowed = BARE_ENVELOPE.to_vec();
        root_allowed.extend(allowed.iter().copied());
        bare_strict_keys(root, &root_allowed)?;
    } else {
        bare_strict_keys(root, &BARE_ENVELOPE)?;
        bare_strict_keys(input, allowed)?;
    }
    let command = PmsNightAuditCommand {
        operation,
        property_id,
        expected_version,
        night_id,
        worker: false,
    };
    command.validate()?;
    Ok(command)
}

#[cfg(test)]
mod bare_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_bare_nested_and_flat_layouts() {
        let start = decode_night_audit_command(json!({
            "operation": "night.start", "propertyId": "prop-1", "expectedVersion": 3,
            "input": {}
        }))
        .unwrap();
        assert_eq!(start.operation(), PmsNightAuditOperation::Start);
        assert_eq!(start.expected_version, Some(3));
        assert_eq!(start.night_id, None);
        assert!(!start.worker);
        let resume = decode_night_audit_command(json!({
            "operation": "night.resume", "propertyId": "prop-1", "expectedVersion": 4,
            "id": "night-1"
        }))
        .unwrap();
        assert_eq!(resume.operation(), PmsNightAuditOperation::Resume);
        assert_eq!(resume.night_id.as_deref(), Some("night-1"));
        let no_version = decode_night_audit_command(json!({
            "operation": "night.start", "propertyId": "prop-1", "input": {}
        }))
        .unwrap();
        assert_eq!(no_version.expected_version, None);
    }

    #[test]
    fn rejects_unknown_op_field_and_bad_envelope() {
        for body in [
            json!({"operation": "night.step", "propertyId": "p", "expectedVersion": 1, "input": {"id": "n"}}),
            json!({"operation": "night.start", "propertyId": "p", "expectedVersion": 1, "input": {"id": "n"}}),
            json!({"operation": "night.resume", "propertyId": "p", "expectedVersion": 1, "input": {"id": "n", "extra": 1}}),
            json!({"operation": "night.resume", "propertyId": "p", "expectedVersion": 1.5, "input": {"id": "n"}}),
            json!({"operation": "night.resume", "propertyId": "p", "expectedVersion": 1, "id": "n", "bogus": 1}),
        ] {
            let error = decode_night_audit_command(body).unwrap_err();
            assert_eq!(error.code, "PMS_NIGHT_AUDIT_REQUEST_INVALID");
        }
    }
}
