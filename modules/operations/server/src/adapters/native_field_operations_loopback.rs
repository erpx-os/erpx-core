use crate::adapters::native_r3_operations::{FieldOperationsFuture, FieldOperationsPort};
use crate::domain::native_r3_operations::{FIELD_SERVICE_MODULE, merge_field_detail};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, header};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const CONTEXT_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");
const CONTEXT_MODULES: HeaderName = HeaderName::from_static("x-erpx-context-modules");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const GENERIC_MESSAGE: &str = "The native Service parts setup is unavailable.";
const MAX_SAFE: i64 = 9_007_199_254_740_991;
const BODY_LIMIT: usize = 2 * 1024 * 1024;
const REQUEST_LIMIT: usize = 65_536;
const COOKIE_LIMIT: usize = 8192;
const RESERVED_PORTS: [u32; 8] = [3000, 3001, 3100, 3103, 5432, 5433, 5435, 8080];

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_FIELD_OPERATIONS_UNAVAILABLE",
        GENERIC_MESSAGE,
    )
}

fn response_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_FIELD_OPERATIONS_RESPONSE_INVALID",
        GENERIC_MESSAGE,
    )
}

fn request_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_FIELD_OPERATIONS_REQUEST_INVALID",
        GENERIC_MESSAGE,
    )
}

fn config_invalid() -> BusinessError {
    BusinessError::invalid("NATIVE_FIELD_OPERATIONS_CONFIG_INVALID", GENERIC_MESSAGE)
}

fn work_context_changed() -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "WORK_CONTEXT_CHANGED", GENERIC_MESSAGE)
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "ORIGIN_FORBIDDEN", GENERIC_MESSAGE)
}

fn host_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NATIVE_FIELD_OPERATIONS_HOST_INVALID",
        GENERIC_MESSAGE,
    )
}

fn cookie_limit() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_FIELD_OPERATIONS_COOKIE_LIMIT",
        GENERIC_MESSAGE,
    )
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn allowed_port(port: u32, production: bool) -> bool {
    (1..=65535).contains(&port)
        && !(3200..=3299).contains(&port)
        && !RESERVED_PORTS.contains(&port)
        && (production || port != 3101)
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn valid_token(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(|c| c.is_control())
}

fn valid_origin_host(origin: &str) -> Option<String> {
    let host = origin.strip_prefix("https://")?;
    if host.is_empty()
        || !host.contains('.')
        || host
            .bytes()
            .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':' | b'\\'))
        || origin != format!("https://{host}")
    {
        return None;
    }
    let labels_ok = host.split('.').all(|label| {
        !label.is_empty()
            && label.chars().count() <= 63
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && label.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
            && label.bytes().last().is_some_and(|b| b.is_ascii_alphanumeric())
    });
    labels_ok.then(|| host.to_owned())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldOperationsHolding {
    pub origin: String,
    pub holding_slug: String,
    pub holding_id: String,
    pub company_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldOperationsRequest {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldOperationsReply {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

pub trait FieldOperationsTransport: Send + Sync {
    fn send<'a>(
        &'a self,
        request: FieldOperationsRequest,
    ) -> Pin<Box<dyn Future<Output = Result<FieldOperationsReply, BusinessError>> + Send + 'a>>;
}

pub struct ReqwestFieldOperationsTransport {
    client: reqwest::Client,
}

impl ReqwestFieldOperationsTransport {
    pub fn new(timeout_ms: u64) -> Result<Self, BusinessError> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .referer(false)
            .timeout(Duration::from_millis(timeout_ms))
            .connect_timeout(Duration::from_millis(timeout_ms.min(5_000)))
            .pool_max_idle_per_host(1)
            .build()
            .map_err(|_| unavailable())?;
        Ok(Self { client })
    }
}

impl FieldOperationsTransport for ReqwestFieldOperationsTransport {
    fn send<'a>(
        &'a self,
        request: FieldOperationsRequest,
    ) -> Pin<Box<dyn Future<Output = Result<FieldOperationsReply, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            let method = if request.method == "POST" {
                reqwest::Method::POST
            } else {
                reqwest::Method::GET
            };
            let mut builder = self.client.request(method, &request.url);
            for (name, value) in &request.headers {
                builder = builder.header(name.as_str(), value.as_str());
            }
            if let Some(body) = &request.body {
                builder = builder.body(body.clone());
            }
            let mut response = builder.send().await.map_err(|_| unavailable())?;
            let status = response.status().as_u16();
            let content_type = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
                if bytes.len() + chunk.len() > BODY_LIMIT {
                    return Err(response_invalid());
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(FieldOperationsReply {
                status,
                content_type,
                body: bytes,
            })
        })
    }
}

fn validate_config(
    base_url: &str,
    timeout_ms: u64,
    production: bool,
    holdings: &[FieldOperationsHolding],
) -> Result<(), BusinessError> {
    if !(250..=30_000).contains(&timeout_ms) || holdings.is_empty() || holdings.len() > 64 {
        return Err(config_invalid());
    }
    let port_text = base_url
        .strip_prefix("http://127.0.0.1:")
        .or_else(|| base_url.strip_prefix("http://[::1]:"))
        .ok_or_else(config_invalid)?;
    let port: u32 = port_text.parse().map_err(|_| config_invalid())?;
    if port_text != port.to_string() || !allowed_port(port, production) {
        return Err(config_invalid());
    }
    let mut hosts = BTreeSet::new();
    let mut slugs = BTreeSet::new();
    let mut holding_ids = BTreeSet::new();
    let mut companies = BTreeSet::new();
    for holding in holdings {
        if valid_origin_host(&holding.origin).is_none()
            || !valid_slug(&holding.holding_slug)
            || !valid_token(&holding.holding_id)
            || !valid_token(&holding.company_id)
            || !hosts.insert(holding.origin.clone())
            || !slugs.insert(holding.holding_slug.clone())
            || !holding_ids.insert(holding.holding_id.clone())
            || !companies.insert(holding.company_id.clone())
        {
            return Err(config_invalid());
        }
    }
    Ok(())
}

pub struct LoopbackFieldOperationsPort {
    base_url: String,
    holdings: Vec<FieldOperationsHolding>,
    transport: Arc<dyn FieldOperationsTransport>,
    now_ms: fn() -> i64,
}

impl LoopbackFieldOperationsPort {
    pub fn new(
        base_url: &str,
        timeout_ms: u64,
        production: bool,
        holdings: Vec<FieldOperationsHolding>,
    ) -> Result<Self, BusinessError> {
        let transport = ReqwestFieldOperationsTransport::new(timeout_ms)?;
        Self::with_transport(base_url, timeout_ms, production, holdings, transport)
    }

    pub fn with_transport(
        base_url: &str,
        timeout_ms: u64,
        production: bool,
        holdings: Vec<FieldOperationsHolding>,
        transport: impl FieldOperationsTransport + 'static,
    ) -> Result<Self, BusinessError> {
        validate_config(base_url, timeout_ms, production, &holdings)?;
        Ok(Self {
            base_url: base_url.to_owned(),
            holdings,
            transport: Arc::new(transport),
            now_ms: now_ms,
        })
    }
}

fn unique_header<'a>(headers: &'a HeaderMap, name: HeaderName) -> Option<Option<&'a str>> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return Some(None);
    }
    Some(first.to_str().ok())
}

fn required_header(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)
        .flatten()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(work_context_changed)
}

fn optional_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name) {
        None => Ok(None),
        Some(Some(value)) => Ok(Some(value.to_owned())),
        Some(None) => Err(work_context_changed()),
    }
}

fn header_list(headers: &HeaderMap, name: HeaderName) -> Vec<String> {
    headers
        .get_all(name)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.chars().count() <= 100)
        .map(str::to_owned)
        .take(64)
        .collect()
}

fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn valid_detail_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && id.chars().count() <= 180
        && !id.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f)
}

struct LoopbackActor {
    user_id: String,
    company_id: String,
    assignment_id: String,
    revision: i64,
    assignment_version: i64,
    branch_slug: Option<String>,
    department_slug: Option<String>,
    modules: Vec<String>,
    permissions: Vec<String>,
}

fn parse_number(value: &str) -> Result<i64, BusinessError> {
    value.parse::<i64>().map_err(|_| work_context_changed())
}

fn loopback_actor(
    headers: &HeaderMap,
    company_id: &str,
) -> Result<LoopbackActor, BusinessError> {
    let company = required_header(headers, CONTEXT_COMPANY)?;
    if company != company_id {
        return Err(work_context_changed());
    }
    Ok(LoopbackActor {
        user_id: required_header(headers, CONTEXT_USER)?,
        company_id: company,
        assignment_id: required_header(headers, CONTEXT_ASSIGNMENT)?,
        revision: parse_number(&required_header(headers, CONTEXT_REVISION)?)?,
        assignment_version: parse_number(&required_header(
            headers,
            CONTEXT_ASSIGNMENT_VERSION,
        )?)?,
        branch_slug: optional_header(headers, WORKSPACE_BRANCH)?,
        department_slug: optional_header(headers, WORKSPACE_DEPARTMENT)?,
        modules: header_list(headers, CONTEXT_MODULES),
        permissions: header_list(headers, CONTEXT_PERMISSIONS),
    })
}

fn origin_host(holding: &FieldOperationsHolding) -> &str {
    holding.origin.strip_prefix("https://").unwrap_or_default()
}

impl LoopbackFieldOperationsPort {
    fn select<'a>(
        &'a self,
        headers: &HeaderMap,
        slug: &str,
        company_id: &str,
    ) -> Result<&'a FieldOperationsHolding, BusinessError> {
        let host = unique_header(headers, header::HOST)
            .flatten()
            .filter(|value| !value.is_empty())
            .ok_or_else(host_invalid)?;
        let holding = self
            .holdings
            .iter()
            .find(|entry| entry.holding_slug == slug)
            .ok_or_else(unavailable)?;
        if origin_host(holding) != host {
            return Err(host_invalid());
        }
        if holding.company_id != company_id {
            return Err(work_context_changed());
        }
        Ok(holding)
    }

    fn outbound(
        &self,
        headers: &HeaderMap,
        holding: &FieldOperationsHolding,
        actor: &LoopbackActor,
        key: Option<&str>,
    ) -> Result<Vec<(String, String)>, BusinessError> {
        let mut out: Vec<(String, String)> = vec![
            ("host".to_owned(), origin_host(holding).to_owned()),
            ("accept".to_owned(), "application/json".to_owned()),
            ("cache-control".to_owned(), "no-cache".to_owned()),
        ];
        if let Some(cookie) = headers.get(header::COOKIE) {
            let cookie = cookie.to_str().map_err(|_| cookie_limit())?;
            if cookie.len() > COOKIE_LIMIT {
                return Err(cookie_limit());
            }
            out.push(("cookie".to_owned(), cookie.to_owned()));
        }
        out.push((
            "x-erpx-context-company".to_owned(),
            actor.company_id.clone(),
        ));
        out.push((
            "x-erpx-context-assignment".to_owned(),
            actor.assignment_id.clone(),
        ));
        out.push((
            "x-erpx-context-revision".to_owned(),
            actor.revision.to_string(),
        ));
        out.push((
            "x-erpx-context-assignment-version".to_owned(),
            actor.assignment_version.to_string(),
        ));
        if let Some(branch) = &actor.branch_slug {
            out.push(("x-erpx-workspace-branch".to_owned(), branch.clone()));
        }
        if let Some(department) = &actor.department_slug {
            out.push(("x-erpx-workspace-department".to_owned(), department.clone()));
        }
        if let Some(key) = key {
            out.push(("origin".to_owned(), holding.origin.clone()));
            out.push(("idempotency-key".to_owned(), key.to_owned()));
            out.push(("content-type".to_owned(), "application/json".to_owned()));
        }
        Ok(out)
    }

    fn operations_url(&self, slug: &str, id: Option<&str>) -> String {
        let mut url = format!(
            "{}/api/v1/holdings/{slug}/field-service/operations",
            self.base_url
        );
        if let Some(id) = id {
            url.push('/');
            url.push_str(&encode_component(id));
        }
        url
    }
}

const REPLY_CODES: &[&str] = &[
    "COMMAND_INCOMPLETE",
    "COMMAND_KEY_REQUIRED",
    "COMMAND_RECEIPT_INVALID",
    "IDEMPOTENCY_CONFLICT",
    "MODULE_FORBIDDEN",
    "NOT_FOUND",
    "OPERATIONS_EXCEPTION_NOT_FOUND",
    "OPERATIONS_INDEPENDENT_REVIEW",
    "OPERATIONS_INPUT_INVALID",
    "OPERATIONS_NATIVE_SOURCE_UNSUPPORTED",
    "OPERATIONS_OWNER_REQUIRED",
    "OPERATIONS_POLICY_UNAVAILABLE",
    "OPERATIONS_SCOPE_REQUIRED",
    "OPERATIONS_SOURCE_INVALID",
    "OPERATIONS_STATE_CHANGED",
    "ORIGIN_FORBIDDEN",
    "PERMISSION_REQUIRED",
    "SOURCE_RECORD_CHANGED",
    "VALIDATION_FAILED",
    "VERSION_CONFLICT",
    "WORK_CONTEXT_CHANGED",
];

fn reply_error(status: u16, body: &Value) -> BusinessError {
    let kind = match status {
        401 => FailureKind::Unauthenticated,
        403 => FailureKind::Forbidden,
        404 => FailureKind::NotFound,
        409 => FailureKind::Conflict,
        422 => FailureKind::InvalidInput,
        _ => return unavailable(),
    };
    let code = body
        .get("error")
        .and_then(|error| error.get("code"))
        .and_then(Value::as_str)
        .and_then(|code| REPLY_CODES.iter().find(|known| **known == code).copied())
        .unwrap_or("NATIVE_FIELD_OPERATIONS_UNAVAILABLE");
    BusinessError::new(kind, code, GENERIC_MESSAGE)
}

fn list_matches(expected: &[String], actual: &Value) -> bool {
    let Some(items) = actual.as_array() else {
        return false;
    };
    let mut actual_set = BTreeSet::new();
    for item in items {
        let Some(text) = item.as_str() else {
            return false;
        };
        actual_set.insert(text.to_owned());
    }
    actual_set.len() == expected.len()
        && expected.iter().all(|value| actual_set.contains(value))
}

fn slug_matches(actual: &Value, expected: &Option<String>) -> bool {
    match expected {
        None => actual.is_null(),
        Some(value) => actual.as_str() == Some(value.as_str()),
    }
}

fn validate_context(
    context: &Value,
    actor: &LoopbackActor,
    holding: &FieldOperationsHolding,
    now: i64,
) -> Result<(), BusinessError> {
    let Some(object) = context.as_object() else {
        return Err(work_context_changed());
    };
    let text = |key: &str| object.get(key).and_then(Value::as_str);
    let number = |key: &str| object.get(key).and_then(Value::as_i64);
    if text("userId") != Some(actor.user_id.as_str())
        || text("holdingId") != Some(holding.holding_id.as_str())
        || text("companyId") != Some(actor.company_id.as_str())
        || text("assignmentId") != Some(actor.assignment_id.as_str())
        || number("revision") != Some(actor.revision)
        || number("assignmentVersion") != Some(actor.assignment_version)
    {
        return Err(work_context_changed());
    }
    let branch_slug = object.get("branchSlug").ok_or_else(work_context_changed)?;
    let department_slug = object
        .get("departmentSlug")
        .ok_or_else(work_context_changed)?;
    if !slug_matches(branch_slug, &actor.branch_slug)
        || !slug_matches(department_slug, &actor.department_slug)
    {
        return Err(work_context_changed());
    }
    for key in ["branchId", "departmentId"] {
        match object.get(key) {
            Some(Value::Null) | Some(Value::String(_)) => {}
            _ => return Err(work_context_changed()),
        }
    }
    if text("role").is_none() || text("assignmentScopeKind").is_none() {
        return Err(work_context_changed());
    }
    let modules = object.get("modules").cloned().unwrap_or(Value::Null);
    let permissions = object.get("permissions").cloned().unwrap_or(Value::Null);
    if !list_matches(&actor.modules, &modules)
        || !list_matches(&actor.permissions, &permissions)
    {
        return Err(work_context_changed());
    }
    match number("expiresAt") {
        Some(expires) if expires > now => Ok(()),
        _ => Err(work_context_changed()),
    }
}

impl LoopbackFieldOperationsPort {
    async fn call(
        &self,
        headers: &HeaderMap,
        holding: &FieldOperationsHolding,
        actor: &LoopbackActor,
        slug: &str,
        id: Option<&str>,
        key: Option<&str>,
        body: Option<String>,
    ) -> Result<Value, BusinessError> {
        let request = FieldOperationsRequest {
            method: if key.is_some() { "POST" } else { "GET" },
            url: self.operations_url(slug, id),
            headers: self.outbound(headers, holding, actor, key)?,
            body,
        };
        let reply = self.transport.send(request).await?;
        let content_type = reply
            .content_type
            .as_deref()
            .and_then(|value| value.split(';').next())
            .map(str::trim);
        if content_type != Some("application/json") || reply.body.len() > BODY_LIMIT {
            return Err(response_invalid());
        }
        let text = String::from_utf8(reply.body).map_err(|_| response_invalid())?;
        let decoded: Value = serde_json::from_str(&text).map_err(|_| response_invalid())?;
        if reply.status != 200 {
            return Err(reply_error(reply.status, &decoded));
        }
        if !decoded.is_object() {
            return Err(response_invalid());
        }
        let context = decoded.get("context").cloned().unwrap_or(Value::Null);
        validate_context(&context, actor, holding, (self.now_ms)())?;
        decoded.get("data").cloned().ok_or_else(response_invalid)
    }
}

fn safe_positive(value: &Value) -> bool {
    value.as_i64().is_some_and(|number| (1..=MAX_SAFE).contains(&number))
}

fn safe_number(value: &Value) -> bool {
    value.as_i64().is_some_and(|number| number.abs() <= MAX_SAFE)
        || value
            .as_u64()
            .is_some_and(|number| number <= MAX_SAFE as u64)
}

fn row_ok(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    object.values().all(|item| {
        item.is_null() || item.is_string() || (item.is_number() && safe_number(item))
    })
}

fn string_fields(object: &Map<String, Value>, keys: &[&str]) -> bool {
    keys.iter()
        .all(|key| object.get(*key).is_some_and(Value::is_string))
}

fn nullable_string_fields(object: &Map<String, Value>, keys: &[&str]) -> bool {
    keys.iter().all(|key| match object.get(*key) {
        Some(Value::Null) | Some(Value::String(_)) => true,
        _ => false,
    })
}

fn valid_exception(exception: &Value, company: &str) -> bool {
    let Some(object) = exception.as_object() else {
        return false;
    };
    if object.get("company_id").and_then(Value::as_str) != Some(company)
        || object.get("source_kind").and_then(Value::as_str) != Some("field_service_order")
        || !safe_positive(object.get("version").unwrap_or(&Value::Null))
        || !safe_positive(object.get("source_version").unwrap_or(&Value::Null))
    {
        return false;
    }
    if !string_fields(
        object,
        &[
            "id",
            "area",
            "source_id",
            "source_reference_json",
            "policy_id",
            "policy_snapshot_json",
            "title",
            "issue",
            "priority",
            "status",
            "owner_id",
            "created_by",
        ],
    ) || !nullable_string_fields(
        object,
        &[
            "branch_id",
            "department_id",
            "escalation_owner_id",
            "resolution",
            "resolved_by",
            "reviewed_by",
        ],
    ) {
        return false;
    }
    if !object.get("updated_at").is_some_and(Value::is_number)
        || !safe_number(object.get("updated_at").unwrap_or(&Value::Null))
        || !object.get("due_at").is_some_and(Value::is_number)
        || !safe_number(object.get("due_at").unwrap_or(&Value::Null))
    {
        return false;
    }
    let Some(source) = object.get("source").and_then(Value::as_object) else {
        return false;
    };
    source.get("kind").and_then(Value::as_str) == Some("field_service_order")
        && source.get("companyId").and_then(Value::as_str) == Some(company)
        && source.get("id").and_then(Value::as_str)
            == object.get("source_id").and_then(Value::as_str)
        && safe_positive(source.get("version").unwrap_or(&Value::Null))
        && string_fields(source, &["title", "status", "href"])
        && nullable_string_fields(source, &["branchId", "departmentId"])
}

fn valid_workspace(data: &Value, company: &str) -> bool {
    let Some(object) = data.as_object() else {
        return false;
    };
    let exceptions = object.get("exceptions").and_then(Value::as_array);
    let policies = object.get("policies").and_then(Value::as_array);
    let people = object.get("people").and_then(Value::as_array);
    let summary = object.get("summary").and_then(Value::as_object);
    if exceptions.is_none()
        || policies.is_none()
        || people.is_none()
        || summary.is_none()
        || !object.get("actorId").is_some_and(Value::is_string)
        || !object.get("canWrite").is_some_and(Value::is_boolean)
        || !object.get("canReview").is_some_and(Value::is_boolean)
    {
        return false;
    }
    let summary = summary.expect("checked object");
    let counts_ok = ["active", "awaitingReview", "escalated", "overdue"].iter().all(|key| {
        summary
            .get(*key)
            .and_then(Value::as_i64)
            .is_some_and(|number| (0..=MAX_SAFE).contains(&number))
    });
    let by_area = summary.get("byArea").and_then(Value::as_object);
    let by_area_ok = by_area.is_some_and(|area| {
        area.values()
            .all(|value| value.as_i64().is_some_and(|number| (0..=MAX_SAFE).contains(&number)))
    });
    if !counts_ok || !by_area_ok {
        return false;
    }
    let policies = policies.expect("checked array");
    let people = people.expect("checked array");
    let exceptions = exceptions.expect("checked array");
    let policies_ok = policies.iter().all(|policy| {
        row_ok(policy)
            && policy.get("company_id").and_then(Value::as_str) == Some(company)
            && safe_positive(policy.get("version").unwrap_or(&Value::Null))
            && policy
                .get("source_kinds_json")
                .is_some_and(Value::is_string)
    });
    let people_ok = people.iter().all(|person| {
        row_ok(person)
            && person.get("id").is_some_and(Value::is_string)
            && person.get("name").is_some_and(Value::is_string)
    });
    policies_ok && people_ok && exceptions.iter().all(|e| valid_exception(e, company))
}

fn valid_detail(data: &Value, company: &str, id: &str) -> bool {
    let Some(object) = data.as_object() else {
        return false;
    };
    let Some(row) = object.get("row").and_then(Value::as_object) else {
        return false;
    };
    if row.get("id").and_then(Value::as_str) != Some(id) {
        return false;
    }
    let mut merged = row.clone();
    merged.insert(
        "source".to_owned(),
        object.get("source").cloned().unwrap_or(Value::Null),
    );
    if !valid_exception(&Value::Object(merged), company)
        || !object.get("canWrite").is_some_and(Value::is_boolean)
        || !object.get("canReview").is_some_and(Value::is_boolean)
    {
        return false;
    }
    let Some(history) = object.get("history").and_then(Value::as_array) else {
        return false;
    };
    history.iter().all(|entry| {
        entry.is_object()
            && entry.get("exception_id").and_then(Value::as_str) == Some(id)
            && entry.get("id").is_some_and(Value::is_string)
            && safe_positive(entry.get("version").unwrap_or(&Value::Null))
            && entry.get("action").is_some_and(Value::is_string)
            && entry.get("reason").is_some_and(Value::is_string)
            && row_ok(entry)
    })
}

impl FieldOperationsPort for LoopbackFieldOperationsPort {
    fn fallback_detail<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &'a str,
        company_id: &'a str,
        id: &'a str,
    ) -> FieldOperationsFuture<'a, Option<Value>> {
        Box::pin(async move {
            if !header_list(headers, CONTEXT_MODULES)
                .iter()
                .any(|module| module == FIELD_SERVICE_MODULE)
            {
                return Ok(None);
            }
            if !valid_detail_id(id) {
                return Err(request_invalid());
            }
            let holding = self.select(headers, holding_slug, company_id)?.clone();
            let actor = loopback_actor(headers, company_id)?;
            let workspace = self
                .call(headers, &holding, &actor, holding_slug, None, None, None)
                .await?;
            if !valid_workspace(&workspace, company_id)
                || workspace.get("actorId").and_then(Value::as_str) != Some(actor.user_id.as_str())
            {
                return Err(response_invalid());
            }
            let detail = self
                .call(
                    headers,
                    &holding,
                    &actor,
                    holding_slug,
                    Some(id),
                    None,
                    None,
                )
                .await?;
            if !valid_detail(&detail, company_id, id) {
                return Err(response_invalid());
            }
            merge_field_detail(workspace, &detail)
                .map(Some)
                .ok_or_else(response_invalid)
        })
    }

    fn command<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &'a str,
        company_id: &'a str,
        body: &'a str,
        key: &'a str,
    ) -> FieldOperationsFuture<'a, Value> {
        Box::pin(async move {
            let holding = self.select(headers, holding_slug, company_id)?.clone();
            if unique_header(headers, header::ORIGIN).flatten() != Some(holding.origin.as_str())
            {
                return Err(origin_forbidden());
            }
            if key.is_empty() || body.len() > REQUEST_LIMIT {
                return Err(request_invalid());
            }
            let actor = loopback_actor(headers, company_id)?;
            let data = self
                .call(
                    headers,
                    &holding,
                    &actor,
                    holding_slug,
                    None,
                    Some(key),
                    Some(body.to_owned()),
                )
                .await?;
            if !data.is_object() {
                return Err(response_invalid());
            }
            Ok(data)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;
    use serde_json::json;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    const NOW: i64 = 1_700_000_000_000;

    fn fixed_now() -> i64 {
        NOW
    }

    #[derive(Default)]
    struct FakeTransport {
        calls: Mutex<Vec<FieldOperationsRequest>>,
        replies: Mutex<VecDeque<FieldOperationsReply>>,
    }

    impl FakeTransport {
        fn push(&self, reply: FieldOperationsReply) {
            self.replies.lock().expect("lock").push_back(reply);
        }
        fn calls(&self) -> Vec<FieldOperationsRequest> {
            self.calls.lock().expect("lock").clone()
        }
    }

    impl FieldOperationsTransport for Arc<FakeTransport> {
        fn send<'a>(
            &'a self,
            request: FieldOperationsRequest,
        ) -> Pin<Box<dyn Future<Output = Result<FieldOperationsReply, BusinessError>> + Send + 'a>>
        {
            Box::pin(async move {
                self.calls.lock().expect("lock").push(request);
                self.replies
                    .lock()
                    .expect("lock")
                    .pop_front()
                    .ok_or_else(unavailable)
            })
        }
    }

    fn holding() -> FieldOperationsHolding {
        FieldOperationsHolding {
            origin: "https://acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            holding_id: "holding-1".to_owned(),
            company_id: "company-1".to_owned(),
        }
    }

    fn port(transport: Arc<FakeTransport>) -> LoopbackFieldOperationsPort {
        let cloned = transport.clone();
        let mut built = LoopbackFieldOperationsPort::with_transport(
            "http://127.0.0.1:4310",
            5_000,
            false,
            vec![holding()],
            cloned,
        )
        .expect("config");
        built.now_ms = fixed_now;
        let _ = transport;
        built
    }

    fn headers() -> HeaderMap {
        let mut map = HeaderMap::new();
        let put = |map: &mut HeaderMap, name: &'static str, value: &str| {
            map.insert(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).expect("value"),
            );
        };
        put(&mut map, "host", "acme.example.test");
        put(&mut map, "x-erpx-context-company", "company-1");
        put(&mut map, "x-erpx-context-user", "user-1");
        put(&mut map, "x-erpx-context-assignment", "assignment-1");
        put(&mut map, "x-erpx-context-revision", "7");
        put(&mut map, "x-erpx-context-assignment-version", "3");
        put(&mut map, "x-erpx-context-modules", "operations,field_service");
        put(
            &mut map,
            "x-erpx-context-permissions",
            "records.read,records.write",
        );
        map
    }

    fn context() -> Value {
        json!({
            "userId": "user-1",
            "holdingId": "holding-1",
            "companyId": "company-1",
            "branchId": null,
            "departmentId": null,
            "branchSlug": null,
            "departmentSlug": null,
            "assignmentId": "assignment-1",
            "assignmentVersion": 3,
            "revision": 7,
            "role": "owner",
            "assignmentScopeKind": "holding",
            "modules": ["operations", "field_service"],
            "permissions": ["records.read", "records.write"],
            "expiresAt": NOW + 60_000,
        })
    }

    fn envelope(data: Value) -> FieldOperationsReply {
        json_reply(200, json!({"context": context(), "data": data}))
    }

    fn json_reply(status: u16, body: Value) -> FieldOperationsReply {
        FieldOperationsReply {
            status,
            content_type: Some("application/json".to_owned()),
            body: serde_json::to_vec(&body).expect("body"),
        }
    }

    fn source() -> Value {
        json!({
            "kind": "field_service_order",
            "id": "order-1",
            "version": 3,
            "title": "Repair",
            "status": "open",
            "companyId": "company-1",
            "branchId": null,
            "departmentId": null,
            "href": "/field-service/order-1",
            "label": "Repair",
        })
    }

    fn exception_row() -> Value {
        json!({
            "id": "field-1",
            "company_id": "company-1",
            "branch_id": null,
            "department_id": null,
            "area": "ops",
            "source_kind": "field_service_order",
            "source_id": "order-1",
            "source_version": 3,
            "source_reference_json": "{}",
            "policy_id": "queue-policy-1",
            "policy_snapshot_json": "{}",
            "title": "Repair",
            "issue": "Broken",
            "priority": "high",
            "status": "open",
            "owner_id": "user-1",
            "escalation_owner_id": null,
            "resolution": null,
            "created_by": "user-1",
            "resolved_by": null,
            "reviewed_by": null,
            "version": 2,
            "created_at": 5,
            "updated_at": 10,
            "due_at": 20,
        })
    }

    fn workspace() -> Value {
        let mut exception = exception_row();
        exception["source"] = source();
        json!({
            "exceptions": [exception],
            "policies": [{"id": "queue-policy-1", "company_id": "company-1", "version": 1, "source_kinds_json": "[\"field_service_order\"]"}],
            "people": [{"id": "user-1", "name": "User One"}],
            "actorId": "user-1",
            "canWrite": true,
            "canReview": false,
            "summary": {"active": 1, "awaitingReview": 0, "escalated": 0, "overdue": 0, "byArea": {"ops": 1}},
        })
    }

    fn detail() -> Value {
        json!({
            "row": exception_row(),
            "source": source(),
            "history": [{"id": "h1", "exception_id": "field-1", "version": 1, "action": "open", "reason": "opened", "created_at": 5}],
            "canWrite": true,
            "canReview": false,
        })
    }

    #[test]
    fn config_rejects_reserved_ports_and_bad_origins() {
        let fake = Arc::new(FakeTransport::default());
        for (base, production) in [
            ("http://127.0.0.1:3100", false),
            ("http://127.0.0.1:3101", false),
            ("http://127.0.0.1:3201", false),
            ("http://127.0.0.1:5432", true),
            ("https://127.0.0.1:4310", false),
            ("http://127.0.0.1:4310/path", false),
            ("http://user@127.0.0.1:4310", false),
            ("http://10.0.0.1:4310", false),
        ] {
            let result = LoopbackFieldOperationsPort::with_transport(
                base,
                5_000,
                production,
                vec![holding()],
                fake.clone(),
            );
            let error = match result {
                Ok(_) => panic!("{base}"),
                Err(error) => error,
            };
            assert_eq!(error.code, "NATIVE_FIELD_OPERATIONS_CONFIG_INVALID", "{base}");
        }
        assert!(
            LoopbackFieldOperationsPort::with_transport(
                "http://127.0.0.1:3101",
                5_000,
                true,
                vec![holding()],
                fake.clone(),
            )
            .is_ok()
        );
        let mut dup = holding();
        dup.company_id = "company-2".to_owned();
        assert!(LoopbackFieldOperationsPort::with_transport(
            "http://127.0.0.1:4310",
            5_000,
            false,
            vec![holding(), dup],
            fake,
        )
        .is_err());
    }

    #[tokio::test]
    async fn fallback_merges_workspace_and_detail() {
        let fake = Arc::new(FakeTransport::default());
        fake.push(envelope(workspace()));
        fake.push(envelope(detail()));
        let built = port(fake.clone());
        let data = built
            .fallback_detail(&headers(), "acme", "company-1", "field-1")
            .await
            .expect("fallback")
            .expect("merged");
        assert_eq!(data["row"]["source"]["kind"], json!("field_service_order"));
        assert_eq!(data["history"][0]["id"], json!("h1"));
        assert_eq!(data["canWrite"], json!(true));
        assert_eq!(data["actorId"], json!("user-1"));
        let calls = fake.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].method, "GET");
        assert_eq!(
            calls[0].url,
            "http://127.0.0.1:4310/api/v1/holdings/acme/field-service/operations"
        );
        assert_eq!(
            calls[1].url,
            "http://127.0.0.1:4310/api/v1/holdings/acme/field-service/operations/field-1"
        );
        assert!(calls[0]
            .headers
            .iter()
            .any(|(name, value)| name == "host" && value == "acme.example.test"));
        assert!(calls[0]
            .headers
            .iter()
            .any(|(name, value)| name == "x-erpx-context-assignment" && value == "assignment-1"));
    }

    #[tokio::test]
    async fn fallback_without_module_returns_none_without_calls() {
        let fake = Arc::new(FakeTransport::default());
        let built = port(fake.clone());
        let mut map = headers();
        map.insert(
            HeaderName::from_static("x-erpx-context-modules"),
            HeaderValue::from_str("operations").expect("value"),
        );
        let data = built
            .fallback_detail(&map, "acme", "company-1", "field-1")
            .await
            .expect("none");
        assert!(data.is_none());
        assert!(fake.calls().is_empty());
    }

    #[tokio::test]
    async fn fallback_rejects_foreign_company_rows() {
        let fake = Arc::new(FakeTransport::default());
        let mut foreign = workspace();
        foreign["exceptions"][0]["company_id"] = json!("company-2");
        fake.push(envelope(foreign));
        let built = port(fake.clone());
        let error = built
            .fallback_detail(&headers(), "acme", "company-1", "field-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_FIELD_OPERATIONS_RESPONSE_INVALID");
        assert_eq!(fake.calls().len(), 1);
    }

    #[tokio::test]
    async fn fallback_rejects_changed_reply_context() {
        let fake = Arc::new(FakeTransport::default());
        let mut stale = context();
        stale["assignmentId"] = json!("assignment-2");
        fake.push(json_reply(200, json!({"context": stale, "data": workspace()})));
        let built = port(fake.clone());
        let error = built
            .fallback_detail(&headers(), "acme", "company-1", "field-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[tokio::test]
    async fn selection_pins_host_slug_and_company() {
        let fake = Arc::new(FakeTransport::default());
        let built = port(fake.clone());
        let mut wrong_host = headers();
        wrong_host.insert(
            HeaderName::from_static("host"),
            HeaderValue::from_str("other.example.test").expect("value"),
        );
        let error = built
            .fallback_detail(&wrong_host, "acme", "company-1", "field-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_FIELD_OPERATIONS_HOST_INVALID");
        let error = built
            .fallback_detail(&headers(), "unknown", "company-1", "field-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_FIELD_OPERATIONS_UNAVAILABLE");
        let error = built
            .fallback_detail(&headers(), "acme", "company-2", "field-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert!(fake.calls().is_empty());
    }

    #[tokio::test]
    async fn command_forwards_body_key_and_origin() {
        let fake = Arc::new(FakeTransport::default());
        fake.push(envelope(json!({"id": "field-1", "status": "acknowledged", "version": 3})));
        let built = port(fake.clone());
        let mut map = headers();
        map.insert(
            HeaderName::from_static("origin"),
            HeaderValue::from_str("https://acme.example.test").expect("value"),
        );
        map.insert(
            HeaderName::from_static("cookie"),
            HeaderValue::from_str("session=abc").expect("value"),
        );
        let body = "{\"entity\":\"exception\",\"id\":\"field-1\",\"action\":\"acknowledge\",\"expectedVersion\":2,\"reason\":\"on it\"}";
        let data = built
            .command(&map, "acme", "company-1", body, "key-1")
            .await
            .expect("command");
        assert_eq!(data["status"], json!("acknowledged"));
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method, "POST");
        assert_eq!(calls[0].body.as_deref(), Some(body));
        assert!(calls[0]
            .headers
            .iter()
            .any(|(name, value)| name == "origin" && value == "https://acme.example.test"));
        assert!(calls[0]
            .headers
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == "key-1"));
        assert!(calls[0]
            .headers
            .iter()
            .any(|(name, value)| name == "cookie" && value == "session=abc"));
    }

    #[tokio::test]
    async fn command_rejects_wrong_origin_before_transport() {
        let fake = Arc::new(FakeTransport::default());
        let built = port(fake.clone());
        let mut map = headers();
        map.insert(
            HeaderName::from_static("origin"),
            HeaderValue::from_str("https://evil.example.test").expect("value"),
        );
        let error = built
            .command(&map, "acme", "company-1", "{}", "key-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ORIGIN_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(fake.calls().is_empty());
    }

    #[tokio::test]
    async fn command_maps_reply_errors_and_limits_cookie() {
        let fake = Arc::new(FakeTransport::default());
        fake.push(json_reply(
            409,
            json!({"error": {"code": "VERSION_CONFLICT", "message": "changed"}}),
        ));
        let built = port(fake.clone());
        let mut map = headers();
        map.insert(
            HeaderName::from_static("origin"),
            HeaderValue::from_str("https://acme.example.test").expect("value"),
        );
        let error = built
            .command(&map, "acme", "company-1", "{}", "key-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "VERSION_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let long_cookie = "x".repeat(COOKIE_LIMIT + 1);
        map.insert(
            HeaderName::from_static("cookie"),
            HeaderValue::from_str(&long_cookie).expect("value"),
        );
        let error = built
            .command(&map, "acme", "company-1", "{}", "key-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_FIELD_OPERATIONS_COOKIE_LIMIT");
        assert_eq!(fake.calls().len(), 1);
    }

    #[tokio::test]
    async fn fallback_rejects_non_json_and_oversized_replies() {
        let fake = Arc::new(FakeTransport::default());
        fake.push(FieldOperationsReply {
            status: 200,
            content_type: Some("text/html".to_owned()),
            body: b"<html>".to_vec(),
        });
        let built = port(fake.clone());
        let error = built
            .fallback_detail(&headers(), "acme", "company-1", "field-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_FIELD_OPERATIONS_RESPONSE_INVALID");
        let fake_two = Arc::new(FakeTransport::default());
        fake_two.push(FieldOperationsReply {
            status: 200,
            content_type: Some("application/json".to_owned()),
            body: vec![b' '; BODY_LIMIT + 1],
        });
        let built_two = port(fake_two);
        let error = built_two
            .fallback_detail(&headers(), "acme", "company-1", "field-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_FIELD_OPERATIONS_RESPONSE_INVALID");
    }
}
