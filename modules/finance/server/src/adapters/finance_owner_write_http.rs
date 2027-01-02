//! Owner-local axum ingress for the native Finance owner-write slice.
//!
//! Transport facts only: exact registered Holding host/origin (browser route),
//! one bounded Idempotency-Key, a typed allow-listed `kind` and caller-owned
//! positional values. The router never resolves a session or mints authority;
//! composition resolves the current Company and validates the wrapped context.
//! The command executes the admitted DML in Rust on the caller-owned
//! serializable unit, with receipt/audit/outbox effects in that same unit. The
//! reply carries only an outcome and a trusted no-op sequencing statement for
//! the caller's existing batch order; no business SQL is returned or authored
use crate::adapters::finance_actor_context::{
    CONTEXT_COMPANY, DenyFinanceActorContext, FinanceActorContext, FinanceActorContextPort,
    deny_actor, require_company_header, resolve_actor, scope_mismatch,
};
use crate::application::finance_owner_write::{OwnerWriteFuture, OwnerWriteOutcome};
use crate::domain::finance_owner_write::{OwnerWriteEnvelope, invalid, supported, validate};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, json, post,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::{collections::BTreeMap, sync::Arc};

const BODY_LIMIT: usize = 512 * 1024;

/// One owner write command. `kind` is an owner allow-listed discriminator and
/// `values` are positional arguments, never SQL text.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnerWriteCommand {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub now: i64,
    /// Optional workflow receipt identity. When present the owner writes the
    /// caller's operation/fingerprint/result/authority in the same unit.
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(default)]
    pub record_id: Option<String>,
    #[serde(default)]
    pub request_hash: Option<String>,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub authority: Option<Value>,
    /// Fragment-template reads only: caller-supplied capability fragments
    /// spliced at the template marker after allow-list validation. Absent
    /// for every write, guard and plain read kind.
    #[serde(default)]
    pub fragments: Option<Vec<String>>,
    /// Built/engineering fragment-template reads only: the rendered
    /// scheduled-feature fragment, admitted only when strict planner
    /// reconstruction from the artifact version / parsed engineering
    /// fields reproduces it byte-for-byte.
    #[serde(default)]
    pub scheduled_fragment: Option<String>,
}

impl OwnerWriteCommand {
    pub fn envelope(&self) -> OwnerWriteEnvelope {
        OwnerWriteEnvelope {
            operation: self.operation.clone(),
            record_id: self.record_id.clone(),
            request_hash: self.request_hash.clone(),
            result: self.result.clone(),
            authority: self.authority.clone(),
        }
    }
}

pub type FinanceOwnerWriteFuture<'a> = OwnerWriteFuture<'a, OwnerWriteOutcome>;

/// Trusted no-op sequencing statement returned after the write has executed in
/// Rust. It carries no business SQL and exists only so the TS caller can keep
/// its receipt/audit/outbox batch in the original order.
pub const SEQUENCING_STATEMENT: &str = "SELECT 1";

pub struct FinanceOwnerWriteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a OwnerWriteCommand,
    pub key: &'a str,
    pub actor: FinanceActorContext,
}

/// Composition-owned session/context resolution. The owner router never mints
/// an actor, Company or authority.
pub trait FinanceOwnerWriteBackend: Send + Sync {
    fn execute<'a>(&'a self, request: FinanceOwnerWriteRequest<'a>) -> FinanceOwnerWriteFuture<'a>;
}

pub type FinancePlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

pub struct FinancePlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub sql: &'a str,
    pub values: &'a [Value],
    pub actor: FinanceActorContext,
}

pub trait FinancePlanExecutePort: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: FinancePlanExecuteRequest<'a>,
    ) -> FinancePlanExecuteFuture<'a>;
}


#[derive(Clone, Debug, Serialize)]
pub struct FinanceOwnerWriteResponse {
    pub data: OwnerWriteOutcome,
}

fn outcome_json(outcome: OwnerWriteOutcome) -> Value {
    let mut data = json!({"ok": true, "kind": outcome.kind, "rows": outcome.rows,
        "sequencing": {"sql": SEQUENCING_STATEMENT, "values": []}});
    if let Some(result) = outcome.result {
        data["result"] = result;
    }
    json!({"data": data})
}

#[derive(Clone)]
pub struct FinanceOwnerWriteTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn FinanceOwnerWriteBackend>,
}

pub struct FinanceOwnerWriteHttpState {
    targets: BTreeMap<(String, String), FinanceOwnerWriteTarget>,
    plan_executor: Option<Arc<dyn FinancePlanExecutePort>>,
    actor: Arc<dyn FinanceActorContextPort>,
    company_targets: BTreeMap<String, Arc<dyn FinanceOwnerWriteBackend>>,
    /// Present only for a single registered Company. A static one-Company
    /// deployment keeps working when the private caller's Company path is a
    /// data fixture, while multiple targets stay fail-closed.
    default_company: Option<Arc<dyn FinanceOwnerWriteBackend>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let key = unique_header(headers, HeaderName::from_static("idempotency-key"))?
        .filter(|key| {
            (8..=180).contains(&key.chars().count())
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
        })
        .ok_or_else(invalid)?
        .to_owned();
    Ok(key)
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    }) || origin
        .strip_prefix("http://127.0.0.1:")
        .is_some_and(|port| {
            !port.is_empty()
                && port.chars().count() <= 5
                && port.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn secured(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn json_response(status: StatusCode, value: Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    secured(response)
}

fn error_response(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    json_response(
        status,
        json!({"error": {"code": error.code, "message": error.message}}),
    )
}

async fn decode(request: Request) -> Result<OwnerWriteCommand, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let content_type = unique_header(request.headers(), header::CONTENT_TYPE)?;
    if content_type != Some("application/json") {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(invalid());
    }
    let command: OwnerWriteCommand = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if !supported(&command.kind) {
        return Err(invalid());
    }
    validate(&command.kind, &command.values)?;
    command.envelope().validate()?;
    Ok(command)
}

fn target<'a>(
    state: &'a FinanceOwnerWriteHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a FinanceOwnerWriteTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?
        .split(':')
        .next()
        .unwrap_or_default()
        .to_owned();
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)?;
    match unique_header(headers, header::ORIGIN)? {
        Some(origin) if origin == target.origin => Ok(()),
        _ => Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        )),
    }
    .map(|()| target)
}

async fn write(
    State(state): State<Arc<FinanceOwnerWriteHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_owned();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let actor = resolve_actor(
            state.actor.as_ref(),
            &host,
            &target.holding_slug,
            &headers,
            "finance.write",
        )
        .await?;
        require_company_header(&actor, &headers)?;
        let key = command_key(&headers)?;
        let command = decode(request).await?;
        target
            .backend
            .execute(FinanceOwnerWriteRequest {
                host: &host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: key.as_str(),
                actor,
            })
            .await
    }
    .await;
    match result {
        Ok(outcome) => json_response(StatusCode::OK, outcome_json(outcome)),
        Err(error) => error_response(error),
    }
}

/// Company-keyed system route for workers holding a Company id but no browser
/// WorkContext. Reachable only on the private native API.
async fn company_write(
    State(state): State<Arc<FinanceOwnerWriteHttpState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let backend = state
            .company_targets
            .get(&company_id)
            .or(state.default_company.as_ref())
            .ok_or_else(missing)?;
        let headers = request.headers().clone();
        let actor = resolve_actor(
            state.actor.as_ref(),
            "",
            &company_id,
            &headers,
            "finance.write",
        )
        .await?;
        require_company_header(&actor, &headers)?;
        if actor.company_id != company_id {
            return Err(scope_mismatch());
        }
        let key = command_key(&headers)?;
        let command = decode(request).await?;
        backend
            .execute(FinanceOwnerWriteRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: key.as_str(),
                actor,
            })
            .await
    }
    .await;
    match result {
        Ok(outcome) => json_response(StatusCode::OK, outcome_json(outcome)),
        Err(error) => error_response(error),
    }
}

struct ResolvedPlan {
    kind: String,
    sql: String,
    values: Vec<Value>,
}

pub fn plan_company_binds(kind: &str, sql: &str) -> Vec<usize> {
    let mut binds = Vec::new();
    let chars: Vec<char> = sql.chars().collect();
    let mut index = 0usize;
    let mut bind = 0usize;
    while index < chars.len() {
        match chars[index] {
            '\'' | '"' => {
                let quote = chars[index];
                index += 1;
                while index < chars.len() {
                    if chars[index] == quote {
                        if index + 1 < chars.len() && chars[index + 1] == quote {
                            index += 2;
                            continue;
                        }
                        index += 1;
                        break;
                    }
                    index += 1;
                }
            }
            '?' => {
                let mut at = index;
                let mut company = false;
                while at > 0 && chars[at - 1] == ' ' {
                    at -= 1;
                }
                if at >= 2 && chars[at - 1] == '>' && chars[at - 2] == '<' {
                    at -= 2;
                    while at > 0 && chars[at - 1] == ' ' {
                        at -= 1;
                    }
                    let end = at;
                    while at > 0
                        && (chars[at - 1].is_ascii_alphanumeric()
                            || matches!(chars[at - 1], '_' | '.' | '\''))
                    {
                        at -= 1;
                    }
                    let word: String = chars[at..end].iter().collect::<String>().to_ascii_lowercase();
                    company = word.ends_with("company_id") || word.ends_with("companyid'");
                } else if at > 0 && chars[at - 1] == '=' {
                    at -= 1;
                    if at > 0 && matches!(chars[at - 1], '<' | '!') {
                        at -= 1;
                    }
                    while at > 0 && chars[at - 1] == ' ' {
                        at -= 1;
                    }
                    let end = at;
                    while at > 0
                        && (chars[at - 1].is_ascii_alphanumeric()
                            || matches!(chars[at - 1], '_' | '.' | '\''))
                    {
                        at -= 1;
                    }
                    let word: String = chars[at..end].iter().collect::<String>().to_ascii_lowercase();
                    company = word.ends_with("company_id") || word.ends_with("companyid'");
                }
                if !company
                    && index + 2 < chars.len()
                    && chars[index + 1] == ':'
                    && chars[index + 2] == ':'
                {
                    let mut fwd = index + 3;
                    while fwd < chars.len()
                        && (chars[fwd].is_ascii_alphanumeric()
                            || matches!(chars[fwd], '_' | '[' | ']' | '(' | ')' | ','))
                    {
                        fwd += 1;
                    }
                    while fwd < chars.len() && chars[fwd] == ' ' {
                        fwd += 1;
                    }
                    let start = fwd;
                    while fwd < chars.len()
                        && (chars[fwd].is_ascii_alphanumeric() || chars[fwd] == '_')
                    {
                        fwd += 1;
                    }
                    let word: String =
                        chars[start..fwd].iter().collect::<String>().to_ascii_lowercase();
                    company = word == "company_id";
                }
                if !company {
                    let mut probe = index;
                    while probe > 0 && chars[probe - 1] == ' ' {
                        probe -= 1;
                    }
                    if probe > 0 && matches!(chars[probe - 1], '(' | ',') {
                        loop {
                            while probe > 0 && chars[probe - 1] == ' ' {
                                probe -= 1;
                            }
                            if probe > 0 && matches!(chars[probe - 1], '(' | ',' | '?') {
                                probe -= 1;
                            } else {
                                break;
                            }
                        }
                        while probe > 0 && chars[probe - 1] == ' ' {
                            probe -= 1;
                        }
                        let end = probe;
                        while probe > 0
                            && (chars[probe - 1].is_ascii_alphanumeric() || chars[probe - 1] == '_')
                        {
                            probe -= 1;
                        }
                        let keyword: String = chars[probe..end]
                            .iter()
                            .collect::<String>()
                            .to_ascii_lowercase();
                        if keyword == "in" {
                            while probe > 0 && chars[probe - 1] == ' ' {
                                probe -= 1;
                            }
                            let end = probe;
                            while probe > 0
                                && (chars[probe - 1].is_ascii_alphanumeric()
                                    || matches!(chars[probe - 1], '_' | '.' | '\''))
                            {
                                probe -= 1;
                            }
                            let word: String = chars[probe..end]
                                .iter()
                                .collect::<String>()
                                .to_ascii_lowercase();
                            company = word.ends_with("company_id")
                                || word.ends_with("companyid'");
                        }
                    }
                }
                if !company {
                    let mut fwd = index + 1;
                    while fwd < chars.len() && chars[fwd] == ' ' {
                        fwd += 1;
                    }
                    while fwd < chars.len() && matches!(chars[fwd], '<' | '>' | '!' | '=') {
                        fwd += 1;
                    }
                    while fwd < chars.len() && chars[fwd] == ' ' {
                        fwd += 1;
                    }
                    let start = fwd;
                    while fwd < chars.len()
                        && (chars[fwd].is_ascii_alphanumeric()
                            || matches!(chars[fwd], '_' | '.' | '\''))
                    {
                        fwd += 1;
                    }
                    let word: String =
                        chars[start..fwd].iter().collect::<String>().to_ascii_lowercase();
                    company = word.ends_with("company_id") || word.ends_with("companyid'");
                }
                if company {
                    binds.push(bind);
                }
                bind += 1;
                index += 1;
            }
            _ => index += 1,
        }
    }
    match kind {
        "finance_rd_sales_document_number_rc" | "finance_rd_sales_document_number_inv" => {
            binds.push(0);
        }
        "finance_rd_document_legacy_field_journal" => {
            binds.push(1);
        }
        _ => {}
    }
    binds
}

pub fn plan_company_unchecked(kind: &str, sql: &str) -> bool {
    let binds = plan_company_binds(kind, sql);
    let mut clean = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\'' | '"' => {
                clean.push(' ');
                while let Some(next) = chars.next() {
                    if next == character {
                        if chars.peek() == Some(&character) {
                            chars.next();
                            continue;
                        }
                        break;
                    }
                }
            }
            _ => clean.push(character.to_ascii_lowercase()),
        }
    }
    let text: Vec<char> = clean.chars().collect();
    let word: Vec<char> = "company_id".chars().collect();
    let mut at = 0usize;
    while at + word.len() <= text.len() {
        if text[at..at + word.len()] != word[..]
            || (at > 0 && (text[at - 1].is_ascii_alphanumeric() || text[at - 1] == '_'))
            || (at + word.len() < text.len()
                && (text[at + word.len()].is_ascii_alphanumeric() || text[at + word.len()] == '_'))
        {
            at += 1;
            continue;
        }
        let mut probe = at + word.len();
        let skip = |mut from: usize| {
            while from < text.len() && text[from] == ' ' {
                from += 1;
            }
            from
        };
        let has_word = |start: usize, wanted: &str| -> bool {
            let wanted: Vec<char> = wanted.chars().collect();
            start + wanted.len() <= text.len()
                && text[start..start + wanted.len()] == wanted[..]
                && (start + wanted.len() >= text.len()
                    || !(text[start + wanted.len()].is_ascii_alphanumeric()
                        || text[start + wanted.len()] == '_'))
        };
        let ordinal = |position: usize| text[..position].iter().filter(|c| **c == '?').count();
        probe = skip(probe);
        while probe < text.len() && text[probe] == ':' {
            probe += 1;
            while probe < text.len()
                && (text[probe].is_ascii_alphanumeric()
                    || matches!(text[probe], '_' | '[' | ']' | '(' | ')' | ','))
            {
                probe += 1;
            }
            probe = skip(probe);
        }
        let mut candidates: Vec<usize> = Vec::new();
        if has_word(probe, "is") {
            probe = skip(probe + 2);
            if has_word(probe, "not") {
                probe = skip(probe + 3);
            }
            if has_word(probe, "distinct") {
                probe = skip(probe + 8);
                if has_word(probe, "from") {
                    probe = skip(probe + 4);
                    if probe < text.len() && text[probe] == '?' {
                        candidates.push(ordinal(probe));
                    }
                }
            }
        } else if has_word(probe, "between") {
            probe += 7;
            let mut found = 0usize;
            while probe < text.len() && found < 2 {
                if text[probe] == '?' {
                    candidates.push(ordinal(probe));
                    found += 1;
                }
                probe += 1;
            }
        } else {
            if has_word(probe, "like") {
                probe += 4;
            } else if has_word(probe, "ilike") {
                probe += 5;
            }
            while probe < text.len() && matches!(text[probe], '<' | '>' | '!' | '=' | '~') {
                probe += 1;
            }
            probe = skip(probe);
            if has_word(probe, "any") {
                probe = skip(probe + 3);
                if probe < text.len() && text[probe] == '(' {
                    probe = skip(probe + 1);
                }
                if probe < text.len() && text[probe] == '?' {
                    candidates.push(ordinal(probe));
                }
            } else if has_word(probe, "in") {
                probe = skip(probe + 2);
                if probe < text.len() && text[probe] == '(' {
                    let mut head = probe + 1;
                    while head < text.len() && matches!(text[head], ' ' | '(') {
                        head += 1;
                    }
                    let subquery = has_word(head, "select")
                        || has_word(head, "with")
                        || has_word(head, "values")
                        || has_word(head, "table");
                    let mut depth = 0usize;
                    while probe < text.len() {
                        match text[probe] {
                            '(' => depth += 1,
                            ')' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            '?' if depth == 1 && !subquery => candidates.push(ordinal(probe)),
                            _ => {}
                        }
                        probe += 1;
                    }
                } else if probe < text.len() && text[probe] == '?' {
                    candidates.push(ordinal(probe));
                }
            } else if probe < text.len() && text[probe] == '?' {
                candidates.push(ordinal(probe));
            }
        }
        if candidates.iter().any(|bind| !binds.contains(bind)) {
            return true;
        }
        at += word.len();
    }
    false
}

fn bind_claimed_company(
    plan: &mut ResolvedPlan,
    claimed: Option<&str>,
) -> Result<String, BusinessError> {
    if plan_company_unchecked(&plan.kind, &plan.sql) {
        return Err(scope_mismatch());
    }
    let mut effective = claimed.map(str::to_owned);
    for position in plan_company_binds(&plan.kind, &plan.sql) {
        let slot = plan.values.get_mut(position).ok_or_else(scope_mismatch)?;
        match slot {
            Value::Null => {
                let company = effective.as_deref().ok_or_else(scope_mismatch)?;
                *slot = json!(company);
            }
            Value::String(company) => match &effective {
                None => effective = Some(company.clone()),
                Some(expected) if expected == company => {}
                Some(_) => return Err(scope_mismatch()),
            },
            _ => return Err(scope_mismatch()),
        }
    }
    Ok(effective.unwrap_or_else(|| "system".to_owned()))
}

fn claimed_actor(company: &str, permission: &str) -> FinanceActorContext {
    FinanceActorContext::new(
        "plan",
        "plan",
        company,
        None,
        None,
        vec![permission.to_owned()],
    )
}

fn with_executed(
    mut data: Value,
    executed: Value,
    kind: &str,
) -> Result<Value, BusinessError> {
    let Value::Object(values) = executed else {
        return Err(plan_unavailable());
    };
    if let Some(rows) = values.get("rows") {
        let valid = rows.as_array().is_some_and(|items| {
            items.len() <= 5000 && items.iter().all(Value::is_object)
        });
        if !valid {
            return Err(plan_unavailable());
        }
    }
    if let Some(affected) = values.get("affected") {
        if !affected.is_number() {
            return Err(plan_unavailable());
        }
    }
    let Value::Object(object) = &mut data else {
        return Err(plan_unavailable());
    };
    object.extend(values);
    object.entry("kind".to_owned()).or_insert_with(|| json!(kind));
    Ok(data)
}

fn guard_parent(kind: &str) -> Option<(&'static str, &'static str, usize)> {
    Some(match kind {
        "finance_guard_thai_single_document" => ("finance_invoices", "id", 0),
        "finance_guard_account_new" => ("finance_charts", "id", 0),
        "finance_guard_journal_balanced" | "finance_guard_journal_batch_fingerprint" => {
            ("finance_journals", "id", 0)
        }
        "finance_guard_payment_not_reversed" => ("finance_payments", "id", 0),
        "finance_guard_fx_run_posted" => ("finance_periods", "id", 0),
        "finance_guard_account_unused" => ("finance_accounts", "id", 0),
        "finance_guard_invoice_outstanding_floor"
        | "finance_guard_supplier_reservation"
        | "finance_guard_commerce_invoice_version" => ("finance_invoices", "id", 0),
        "finance_guard_asset_policy_absent" => ("finance_assets", "id", 0),
        "finance_guard_withholding_unremitted" | "finance_guard_withholding_remitted_bit" => {
            ("finance_withholding_remittance_items", "assessment_id", 0)
        }
        "finance_guard_thai_document_active" => ("finance_issued_thai_documents", "id", 0),
        "finance_guard_count_open_period" => ("finance_periods", "id", 0),
        _ => return None,
    })
}

fn plan_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_COMMAND_PLAN_UNAVAILABLE",
        "The native Finance command plan is unavailable.",
    )
}

fn resolve_read_plan(
    command: &OwnerWriteCommand,
    headers: &HeaderMap,
) -> Result<ResolvedPlan, BusinessError> {
    if let Some(fragments) = &command.fragments {
        let statement =
            crate::adapters::native_finance_read_sql::fragment_template(&command.kind)
                .ok_or_else(invalid)?;
        let assembled = match &command.scheduled_fragment {
            Some(scheduled) => crate::adapters::native_finance_read_sql::assembled_scheduled_fragment_read(
                &command.kind,
                fragments,
                scheduled,
            ),
            None => crate::adapters::native_finance_read_sql::assembled_fragment_read(
                &command.kind,
                fragments,
            ),
        }
        .and_then(|result| result.ok())
        .ok_or_else(invalid)?;
        if command.values.len() != statement.bind_count
            || assembled.matches('?').count() != statement.bind_count
        {
            return Err(invalid());
        }
        return Ok(ResolvedPlan {
            kind: command.kind.clone(),
            sql: assembled,
            values: command.values.clone(),
        });
    }
    if command.scheduled_fragment.is_some() {
        return Err(invalid());
    }
    if let Some(guard) = crate::adapters::native_finance_read_sql::guard_statement(&command.kind) {
        let operation = command.operation.as_deref().ok_or_else(invalid)?;
        if command.values.len() != guard.bind_count {
            return Err(invalid());
        }
        let key = unique_header(headers, HeaderName::from_static("idempotency-key"))?;
        let mut values = vec![json!(key), json!(operation)];
        values.extend(command.values.iter().cloned());
        let mut condition = guard.condition.to_owned();
        if let Some((parent, column, at)) = guard_parent(&command.kind) {
            let parent_id = command.values.get(at).cloned().ok_or_else(invalid)?;
            condition.push_str(&format!(
                " AND EXISTS(SELECT 1 FROM {parent} WHERE {column}=? AND company_id=?)"
            ));
            values.push(parent_id);
            values.push(Value::Null);
        }
        let sql = format!("INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)", condition);
        return Ok(ResolvedPlan {
            kind: command.kind.clone(),
            values,
            sql,
        });
    }
    if crate::adapters::native_finance_read_sql::is_fragment_read(&command.kind) {
        return Err(invalid());
    }
    let statement = crate::adapters::native_finance_read_sql::read_statement(&command.kind)
        .ok_or_else(invalid)?;
    if command.values.len() != statement.bind_count {
        return Err(invalid());
    }
    Ok(ResolvedPlan {
        kind: command.kind.clone(),
        sql: statement.sql.to_owned(),
        values: command.values.clone(),
    })
}

fn resolve_lock_plan(command: &OwnerWriteCommand) -> Result<ResolvedPlan, BusinessError> {
    if !command.kind.starts_with("finance_lock_") {
        return Err(invalid());
    }
    let lock = crate::adapters::native_finance_lock_sql::lock_statement(&command.kind)
        .ok_or_else(invalid)?;
    if command.values.len() != lock.bind_count {
        return Err(invalid());
    }
    Ok(ResolvedPlan {
        kind: command.kind.clone(),
        sql: lock.sql.to_owned(),
        values: command.values.clone(),
    })
}

async fn execute_resolved(
    state: &FinanceOwnerWriteHttpState,
    host: &str,
    holding_slug: &str,
    headers: &HeaderMap,
    actor: FinanceActorContext,
    plan: ResolvedPlan,
) -> Result<Value, BusinessError> {
    let data = json!({"statements": [{"sql": plan.sql, "values": plan.values}]});
    let Some(executor) = state.plan_executor.as_ref() else {
        return Ok(data);
    };
    let outcome = executor
        .execute_plan(FinancePlanExecuteRequest {
            host,
            holding_slug,
            headers,
            kind: &plan.kind,
            sql: &plan.sql,
            values: &plan.values,
            actor,
        })
        .await?;
    with_executed(data, outcome, &plan.kind)
}

async fn plan_read(
    State(state): State<Arc<FinanceOwnerWriteHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        if unique_header(request.headers(), header::CONTENT_TYPE)? != Some("application/json") {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let command: OwnerWriteCommand = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        validate(&command.kind, &command.values)?;
        let mut resolved = resolve_read_plan(&command, &headers)?;
        let claimed = unique_header(&headers, CONTEXT_COMPANY)?;
        let company = bind_claimed_company(&mut resolved, claimed.as_deref())?;
        let actor = claimed_actor(&company, "finance.read");
        execute_resolved(&state, &target.host, &target.holding_slug, &headers, actor, resolved).await
    }
    .await;
    match result {
        Ok(data) => json_response(StatusCode::OK, json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn plan_lock(
    State(state): State<Arc<FinanceOwnerWriteHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        if unique_header(request.headers(), header::CONTENT_TYPE)? != Some("application/json") {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let command: OwnerWriteCommand = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        validate(&command.kind, &command.values)?;
        let mut resolved = resolve_lock_plan(&command)?;
        let claimed = unique_header(&headers, CONTEXT_COMPANY)?;
        let company = bind_claimed_company(&mut resolved, claimed.as_deref())?;
        let actor = claimed_actor(&company, "finance.write");
        execute_resolved(&state, &target.host, &target.holding_slug, &headers, actor, resolved).await
    }
    .await;
    match result {
        Ok(data) => json_response(StatusCode::OK, json!({"data": data})),
        Err(error) => error_response(error),
    }
}

fn configured_targets(
    targets: Vec<FinanceOwnerWriteTarget>,
) -> Result<BTreeMap<(String, String), FinanceOwnerWriteTarget>, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        let host = target.host.split(':').next().unwrap_or_default().to_owned();
        if host.is_empty()
            || target.holding_slug.is_empty()
            || target.holding_slug.chars().count() > 128
            || !target.holding_slug.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
            })
            || !valid_origin(&target.origin)
            || configured
                .insert((host, target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(invalid());
        }
    }
    Ok(configured)
}

pub fn owner_write_router(targets: Vec<FinanceOwnerWriteTarget>) -> Result<Router, BusinessError> {
    owner_write_router_with_actor(targets, deny_actor())
}

pub fn owner_write_router_with_actor(
    targets: Vec<FinanceOwnerWriteTarget>,
    actor: Arc<dyn FinanceActorContextPort>,
) -> Result<Router, BusinessError> {
    owner_write_router_with_plan_executor_and_actor(targets, None, actor)
}

pub fn owner_write_router_with_plan_executor(
    targets: Vec<FinanceOwnerWriteTarget>,
    plan_executor: Option<Arc<dyn FinancePlanExecutePort>>,
) -> Result<Router, BusinessError> {
    owner_write_router_with_plan_executor_and_actor(targets, plan_executor, deny_actor())
}

pub fn owner_write_router_with_plan_executor_and_actor(
    targets: Vec<FinanceOwnerWriteTarget>,
    plan_executor: Option<Arc<dyn FinancePlanExecutePort>>,
    actor: Arc<dyn FinanceActorContextPort>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/owner-write",
            post(write),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/lock-plan",
            post(plan_lock),
        )
        .with_state(Arc::new(FinanceOwnerWriteHttpState {
            targets: configured_targets(targets)?,
            plan_executor,
            actor,
            company_targets: BTreeMap::new(),
            default_company: None,
        })))
}

pub fn command_plan_router(targets: Vec<FinanceOwnerWriteTarget>) -> Result<Router, BusinessError> {
    command_plan_router_with_actor(targets, deny_actor())
}

pub fn command_plan_router_with_actor(
    targets: Vec<FinanceOwnerWriteTarget>,
    actor: Arc<dyn FinanceActorContextPort>,
) -> Result<Router, BusinessError> {
    command_plan_router_with_plan_executor_and_actor(targets, None, actor)
}

pub fn command_plan_router_with_plan_executor(
    targets: Vec<FinanceOwnerWriteTarget>,
    plan_executor: Option<Arc<dyn FinancePlanExecutePort>>,
) -> Result<Router, BusinessError> {
    command_plan_router_with_plan_executor_and_actor(targets, plan_executor, deny_actor())
}

pub fn command_plan_router_with_plan_executor_and_actor(
    targets: Vec<FinanceOwnerWriteTarget>,
    plan_executor: Option<Arc<dyn FinancePlanExecutePort>>,
    actor: Arc<dyn FinanceActorContextPort>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/lock-plan",
            post(plan_lock),
        )
        .with_state(Arc::new(FinanceOwnerWriteHttpState {
            targets: configured_targets(targets)?,
            plan_executor,
            actor,
            company_targets: BTreeMap::new(),
            default_company: None,
        })))
}

pub fn owner_write_company_router(
    pairs: Vec<(String, Arc<dyn FinanceOwnerWriteBackend>)>,
) -> Result<Router, BusinessError> {
    owner_write_company_router_with_actor(pairs, deny_actor())
}

pub fn owner_write_company_router_with_actor(
    pairs: Vec<(String, Arc<dyn FinanceOwnerWriteBackend>)>,
    actor: Arc<dyn FinanceActorContextPort>,
) -> Result<Router, BusinessError> {
    let mut company_targets = BTreeMap::new();
    for (company, backend) in pairs {
        if company.is_empty() || company_targets.insert(company, backend).is_some() {
            return Err(invalid());
        }
    }
    let default_company = if company_targets.len() == 1 {
        company_targets.values().next().cloned()
    } else {
        None
    };
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/finance/owner-write",
            post(company_write),
        )
        .with_state(Arc::new(FinanceOwnerWriteHttpState {
            targets: BTreeMap::new(),
            plan_executor: None,
            actor,
            company_targets,
            default_company,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        seen: Mutex<Vec<(String, String)>>,
        envelopes: Mutex<Vec<OwnerWriteEnvelope>>,
        values: Mutex<Vec<Vec<Value>>>,
    }

    impl FinanceOwnerWriteBackend for FakeBackend {
        fn execute<'a>(
            &'a self,
            request: FinanceOwnerWriteRequest<'a>,
        ) -> FinanceOwnerWriteFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push((request.command.kind.clone(), request.key.to_owned()));
            let envelope = request.command.envelope();
            self.envelopes.lock().unwrap().push(envelope.clone());
            self.values
                .lock()
                .unwrap()
                .push(request.command.values.clone());
            let kind = request.command.kind.clone();
            Box::pin(async move {
                Ok(OwnerWriteOutcome {
                    kind,
                    rows: 1,
                    result: envelope.result,
                })
            })
        }
    }

    fn state(target: FinanceOwnerWriteTarget) -> Arc<FinanceOwnerWriteHttpState> {
        state_with_executor(target, None)
    }

    fn state_with_executor(
        target: FinanceOwnerWriteTarget,
        plan_executor: Option<Arc<dyn FinancePlanExecutePort>>,
    ) -> Arc<FinanceOwnerWriteHttpState> {
        state_with_actor(target, plan_executor, test_actor())
    }

    fn test_actor() -> Arc<dyn FinanceActorContextPort> {
        crate::adapters::finance_actor_context::static_actor(
            "company-1",
            None,
            None,
            &["finance.read", "finance.write"],
        )
    }

    fn state_with_actor(
        target: FinanceOwnerWriteTarget,
        plan_executor: Option<Arc<dyn FinancePlanExecutePort>>,
        actor: Arc<dyn FinanceActorContextPort>,
    ) -> Arc<FinanceOwnerWriteHttpState> {
        Arc::new(FinanceOwnerWriteHttpState {
            targets: BTreeMap::from([((target.host.clone(), target.holding_slug.clone()), target)]),
            plan_executor,
            actor,
            company_targets: BTreeMap::new(),
            default_company: None,
        })
    }

    fn post(origin: Option<&str>, key: Option<&str>, body: &str) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("content-type", "application/json");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    #[test]
    fn configuration_rejects_unregistered_or_duplicate_targets() {
        let backend: Arc<dyn FinanceOwnerWriteBackend> = Arc::new(FakeBackend::default());
        let good = FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(owner_write_router(vec![good.clone()]).is_ok());
        let mut bad = good.clone();
        bad.origin = "http://acme.example.test".into();
        assert!(owner_write_router(vec![bad]).is_err());
        assert!(owner_write_router(vec![good.clone(), good]).is_err());
    }

    #[tokio::test]
    async fn write_requires_exact_origin_and_key_and_forwards_kind() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        let body = r#"{"kind":"finance_stmt_1","values":[1,"id"],"now":1}"#;
        let response = write(
            State(state.clone()),
            Path("acme".into()),
            post(Some("https://evil.test"), Some("owner-key-0001"), body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let response = write(
            State(state.clone()),
            Path("acme".into()),
            post(Some("https://acme.example.test"), None, body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let response = write(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0001"),
                body,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let payload: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["data"]["kind"], "finance_stmt_1");
        assert_eq!(payload["data"]["rows"], 1);
        assert_eq!(payload["data"]["sequencing"]["sql"], SEQUENCING_STATEMENT);
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [("finance_stmt_1".to_owned(), "owner-key-0001".to_owned())]
        );
    }

    #[tokio::test]
    async fn unknown_kinds_are_rejected_before_the_backend() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        let response = write(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0002"),
                r#"{"kind":"not_an_owner_write","values":[1]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn holding_scoped_kinds_reach_backend_on_both_generic_routes() {
        let kinds = ["elimination_insert", "run_insert", "journal_post"];
        let backend = Arc::new(FakeBackend::default());
        let state = state(target(backend.clone()));
        for kind in kinds {
            let body = format!(r#"{{"kind":"{kind}","values":[1]}}"#);
            let response = write(
                State(state.clone()),
                Path("acme".into()),
                post(
                    Some("https://acme.example.test"),
                    Some("owner-key-holding"),
                    &body,
                ),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK, "{kind}");
        }
        assert_eq!(
            backend
                .seen
                .lock()
                .unwrap()
                .iter()
                .map(|(kind, _)| kind.as_str())
                .collect::<Vec<_>>(),
            kinds
        );
        let company_backend = Arc::new(FakeBackend::default());
        let company_state = Arc::new(FinanceOwnerWriteHttpState {
            targets: BTreeMap::new(),
            plan_executor: None,
            actor: test_actor(),
            company_targets: BTreeMap::from([(
                "company-1".to_owned(),
                company_backend.clone() as Arc<dyn FinanceOwnerWriteBackend>,
            )]),
            default_company: None,
        });
        for kind in kinds {
            let body = format!(r#"{{"kind":"{kind}","values":[1]}}"#);
            let response = company_write(
                State(company_state.clone()),
                Path("company-1".into()),
                post(None, Some("owner-key-holding"), &body),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK, "{kind}");
        }
        assert_eq!(
            company_backend
                .seen
                .lock()
                .unwrap()
                .iter()
                .map(|(kind, _)| kind.as_str())
                .collect::<Vec<_>>(),
            kinds
        );
    }

    #[tokio::test]
    async fn unauthenticated_write_and_company_write_fail_before_decode() {
        let backend = Arc::new(FakeBackend::default());
        let denied = state_with_actor(
            target(backend.clone()),
            None,
            crate::adapters::finance_actor_context::deny_actor(),
        );
        let response = write(
            State(denied.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"not_an_owner_write","values":[1]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let company_denied = Arc::new(FinanceOwnerWriteHttpState {
            targets: BTreeMap::new(),
            plan_executor: None,
            actor: crate::adapters::finance_actor_context::deny_actor(),
            company_targets: BTreeMap::from([(
                "company-1".to_owned(),
                backend.clone() as Arc<dyn FinanceOwnerWriteBackend>,
            )]),
            default_company: None,
        });
        let response = company_write(
            State(company_denied),
            Path("company-1".into()),
            post(None, None, r#"{"kind":"not_an_owner_write","values":[1]}"#),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(backend.seen.lock().unwrap().is_empty());
        let _ = denied;
    }

    #[tokio::test]
    async fn sql_text_in_values_is_rejected() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        let response = write(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0003"),
                r#"{"kind":"finance_stmt_1","values":[{"sql":"DELETE FROM finance_journals"}]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn company_money_write_returns_sequencing_only_reply() {
        let backend = Arc::new(FakeBackend::default());
        let company_state = Arc::new(FinanceOwnerWriteHttpState {
            targets: BTreeMap::new(),
            plan_executor: None,
            actor: test_actor(),
            company_targets: BTreeMap::from([(
                "company-1".to_owned(),
                backend.clone() as Arc<dyn FinanceOwnerWriteBackend>,
            )]),
            default_company: None,
        });
        let request = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("content-type", "application/json")
            .header("idempotency-key", "owner-key-money1")
            .header("x-erpx-context-company", "company-1")
            .body(Body::from(
                r#"{"kind":"money_snapshot_insert","values":["company-1","journal","source-1","sale","2026-01-01","THB",2,100,100,"fx-1",true,1]}"#
                    .to_owned(),
            ))
            .unwrap();
        let response = company_write(State(company_state), Path("company-1".into()), request).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let payload: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["data"]["ok"], serde_json::json!(true));
        assert_eq!(payload["data"]["kind"], "money_snapshot_insert");
        assert_eq!(payload["data"]["rows"], 1);
        assert_eq!(payload["data"]["sequencing"]["sql"], SEQUENCING_STATEMENT);
        assert_eq!(
            payload["data"]["sequencing"]["values"],
            serde_json::json!([])
        );
        assert_eq!(
            payload["data"]["sequencing"],
            serde_json::json!({"sql": SEQUENCING_STATEMENT, "values": []})
        );
        assert!(payload["data"].get("sql").is_none());
        assert!(payload["data"].get("template").is_none());
        assert!(payload["data"].get("ledger").is_none());
        assert!(payload["data"].get("statements").is_none());
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [(
                "money_snapshot_insert".to_owned(),
                "owner-key-money1".to_owned()
            )]
        );
    }

    #[tokio::test]
    async fn company_money_write_rejects_company_header_mismatch_before_backend() {
        let backend = Arc::new(FakeBackend::default());
        let company_state = Arc::new(FinanceOwnerWriteHttpState {
            targets: BTreeMap::new(),
            plan_executor: None,
            actor: test_actor(),
            company_targets: BTreeMap::from([(
                "company-1".to_owned(),
                backend.clone() as Arc<dyn FinanceOwnerWriteBackend>,
            )]),
            default_company: None,
        });
        let request = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("content-type", "application/json")
            .header("idempotency-key", "owner-key-money2")
            .header("x-erpx-context-company", "company-2")
            .body(Body::from(
                r#"{"kind":"money_snapshot_insert","values":["company-1","journal","source-1","sale","2026-01-01","THB",2,100,100,"fx-1",true,1]}"#
                    .to_owned(),
            ))
            .unwrap();
        let response = company_write(State(company_state), Path("company-1".into()), request).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let payload: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["error"]["code"], "FINANCE_ACTOR_SCOPE_MISMATCH");
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn command_plan_without_executor_returns_plan_statements() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        let response = plan_read(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-1","policy-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let payload: Value = serde_json::from_slice(&bytes).unwrap();
        let expected =
            crate::adapters::native_finance_read_sql::read_statement("finance_rd_asset_policy_row")
                .expect("registered read")
                .sql;
        assert_eq!(payload["data"]["statements"][0]["sql"], expected);
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["company-1", "policy-1"])
        );
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn command_plan_fin4_family_returns_plan_statements_without_executor() {
        let backend = Arc::new(FakeBackend::default());
        let cases: &[(&str, &str)] = &[
            (
                "finance_rd_fin4_customer_party",
                r#"["party-1","company-1"]"#,
            ),
            (
                "finance_rd_fin4_revenue_contract_row",
                r#"["contract-1","company-1"]"#,
            ),
            (
                "finance_rd_fin4_payment_row",
                r#"["payment-1","company-1"]"#,
            ),
            (
                "finance_rd_fin4_active_chart_row",
                r#"["chart-1","company-1"]"#,
            ),
            ("finance_rd_fin4_period_row", r#"["period-1","company-1"]"#),
            ("finance_rd_fin4_bank_txn_row", r#"["txn-1","company-1"]"#),
            ("finance_rd_fin4_control_accounts", r#"["company-1"]"#),
            (
                "finance_rd_fin4_bank_closing",
                r#"["company-1","bank-1","2026-01-31"]"#,
            ),
            (
                "finance_rd_fin4_ledger_signed",
                r#"["company-1","account-1","2026-01-31"]"#,
            ),
        ];
        for (kind, values) in cases {
            let state = state(FinanceOwnerWriteTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: backend.clone(),
            });
            let body = format!(r#"{{"kind":"{kind}","values":{values}}}"#);
            let response = plan_read(
                State(state),
                Path("acme".into()),
                post(Some("https://acme.example.test"), None, &body),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK, "{kind}");
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let payload: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(payload["data"]["statements"].as_array().map(Vec::len), Some(1), "{kind}");
            assert!(payload["data"]["statements"][0]["sql"].as_str().is_some_and(|sql| !sql.is_empty()), "{kind}");
            assert!(payload["data"].get("sql").is_none(), "{kind}");
        }
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn command_plan_rejects_write_kinds_wrong_binds_and_foreign_origin() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });

        // A write kind is never planable as a read.
        let response = plan_read(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_stmt_1","values":["company-1","id-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

        // The value count must match the planned statement's binds.
        let response = plan_read(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

        // The registered origin is enforced for plan reads too.
        let response = plan_read(
            State(state),
            Path("acme".into()),
            post(
                Some("https://evil.test"),
                None,
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-1","policy-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn write_forwards_the_envelope_and_returns_the_caller_result() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        let body = r#"{"kind":"currency_preference_insert","values":["company","user","THB",1],"now":1,"operation":"money.preference.set","recordId":"company:user","requestHash":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","result":{"currency":"THB"},"authority":{"companyId":"company"}}"#;
        let response = write(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-envelope"),
                body,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let payload: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["data"]["result"], json!({"currency": "THB"}));
        assert_eq!(payload["data"]["sequencing"]["sql"], SEQUENCING_STATEMENT);
        let envelopes = backend.envelopes.lock().unwrap();
        assert_eq!(envelopes.len(), 1);
        assert_eq!(
            envelopes[0].operation.as_deref(),
            Some("money.preference.set")
        );
        assert_eq!(envelopes[0].record_id.as_deref(), Some("company:user"));
        assert_eq!(
            envelopes[0].request_hash.as_deref(),
            Some("a".repeat(64).as_str())
        );
    }

    #[tokio::test]
    async fn write_rejects_unbounded_envelope_before_the_backend() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        for body in [
            r#"{"kind":"currency_preference_insert","values":["a"],"operation":"bad operation"}"#,
            r#"{"kind":"currency_preference_insert","values":["a"],"requestHash":"short"}"#,
            r#"{"kind":"currency_preference_insert","values":["a"],"authority":[]}"#,
        ] {
            let response = write(
                State(state.clone()),
                Path("acme".into()),
                post(
                    Some("https://acme.example.test"),
                    Some("owner-key-invalid-env"),
                    body,
                ),
            )
            .await;
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    async fn body_text(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn assert_secured(response: &Response) {
        assert_eq!(response.headers()["content-type"], "application/json");
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(response.headers()["referrer-policy"], "no-referrer");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    }

    const INVALID_BODY: &str = r#"{"error":{"code":"FINANCE_OWNER_WRITE_INVALID","message":"Review the finance owner write request."}}"#;

    fn target(backend: Arc<dyn FinanceOwnerWriteBackend>) -> FinanceOwnerWriteTarget {
        FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    #[tokio::test]
    async fn write_success_exact_bytes_and_security_headers() {
        let backend = Arc::new(FakeBackend::default());
        let response = write(
            State(state(target(backend.clone()))),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0004"),
                r#"{"kind":"finance_stmt_1","values":[1,"id"],"now":1}"#,
            ),
        )
        .await;
        assert_secured(&response);
        let (status, body) = body_text(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":{"kind":"finance_stmt_1","ok":true,"rows":1,"sequencing":{"sql":"SELECT 1","values":[]}}}"#
        );
    }

    #[tokio::test]
    async fn write_errors_exact_bytes_status_and_headers() {
        let backend = Arc::new(FakeBackend::default());
        let mounted = state(target(backend.clone()));
        // Unknown holding: NOT_FOUND.
        let response = write(
            State(mounted.clone()),
            Path("nope".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0005"),
                r#"{"kind":"finance_stmt_1","values":[1],"now":1}"#,
            ),
        )
        .await;
        assert_secured(&response);
        let (status, body) = body_text(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );
        // Foreign origin: ORIGIN_FORBIDDEN.
        let response = write(
            State(mounted.clone()),
            Path("acme".into()),
            post(
                Some("https://evil.test"),
                Some("owner-key-0005"),
                r#"{"kind":"finance_stmt_1","values":[1],"now":1}"#,
            ),
        )
        .await;
        assert_secured(&response);
        let (status, body) = body_text(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            body,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );
        // Missing idempotency key: FINANCE_OWNER_WRITE_INVALID.
        let response = write(
            State(mounted),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_stmt_1","values":[1],"now":1}"#,
            ),
        )
        .await;
        assert_secured(&response);
        let (status, body) = body_text(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, INVALID_BODY);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn company_write_forwards_without_origin_and_rejects_unknown_company() {
        let backend = Arc::new(FakeBackend::default());
        let backend_dyn: Arc<dyn FinanceOwnerWriteBackend> = backend.clone();
        let mounted = Arc::new(FinanceOwnerWriteHttpState {
            targets: BTreeMap::new(),
            plan_executor: None,
            actor: test_actor(),
            company_targets: BTreeMap::from([("company-1".to_owned(), backend_dyn)]),
            default_company: None,
        });
        let body = r#"{"kind":"finance_stmt_1","values":[1,"id"],"now":1}"#;
        // The TS system variant sends no Origin header.
        let response = company_write(
            State(mounted.clone()),
            Path("company-1".into()),
            post(None, Some("owner-key-0006"), body),
        )
        .await;
        assert_secured(&response);
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            text,
            r#"{"data":{"kind":"finance_stmt_1","ok":true,"rows":1,"sequencing":{"sql":"SELECT 1","values":[]}}}"#
        );
        let response = company_write(
            State(mounted),
            Path("company-9".into()),
            post(None, Some("owner-key-0006"), body),
        )
        .await;
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            text,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [("finance_stmt_1".to_owned(), "owner-key-0006".to_owned())]
        );
    }

    #[tokio::test]
    async fn lock_plan_without_executor_returns_plan_and_rejects_other_kinds() {
        let backend = Arc::new(FakeBackend::default());
        let mounted = state(target(backend.clone()));
        let response = plan_lock(
            State(mounted.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_lock_charts_dimensions_share","values":[]}"#,
            ),
        )
        .await;
        assert_secured(&response);
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::OK);
        assert!(text.contains("LOCK TABLE"), "{text}");
        assert!(text.contains("statements"), "{text}");
        // A read kind and a write kind are never planable as a lock.
        for body in [
            r#"{"kind":"finance_rd_asset_policy_row","values":["company-1","policy-1"]}"#,
            r#"{"kind":"finance_stmt_1","values":[1]}"#,
            r#"{"kind":"finance_lock_charts_dimensions_share","values":["extra"]}"#,
        ] {
            let response = plan_lock(
                State(mounted.clone()),
                Path("acme".into()),
                post(Some("https://acme.example.test"), None, body),
            )
            .await;
            let (status, text) = body_text(response).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
            assert_eq!(text, INVALID_BODY, "{body}");
        }
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn command_plan_router_matches_host_with_port() {
        let backend = Arc::new(FakeBackend::default());
        let registered = FinanceOwnerWriteTarget {
            host: "acme.example.test:8443".into(),
            ..target(backend.clone())
        };
        assert!(command_plan_router(vec![registered]).is_ok());
        // The TS read client sends Host = URL(origin).host, port included;
        // the lookup strips the port, so the registered key must strip it too.
        let mounted = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            ..target(backend.clone())
        });
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/finance/command-plan")
            .header("host", "acme.example.test:8443")
            .header("origin", "https://acme.example.test")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-1","policy-1"]}"#,
            ))
            .unwrap();
        let response = plan_read(State(mounted), Path("acme".into()), request).await;
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn plan_routes_reject_non_json_content_type() {
        let backend = Arc::new(FakeBackend::default());
        let mounted = state(target(backend.clone()));
        let request = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test")
            .header("content-type", "text/plain")
            .body(Body::from(
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-1","policy-1"]}"#,
            ))
            .unwrap();
        let response = plan_read(State(mounted.clone()), Path("acme".into()), request).await;
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(text, INVALID_BODY);
        let request = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test")
            .header("content-type", "text/plain")
            .body(Body::from(
                r#"{"kind":"finance_lock_charts_dimensions_share","values":[]}"#,
            ))
            .unwrap();
        let response = plan_lock(State(mounted), Path("acme".into()), request).await;
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(text, INVALID_BODY);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    struct ProbeExecutor {
        seen: Arc<Mutex<Vec<(String, String, Vec<Value>)>>>,
        deny: bool,
    }

    impl FinancePlanExecutePort for ProbeExecutor {
        fn execute_plan<'a>(
            &'a self,
            request: FinancePlanExecuteRequest<'a>,
        ) -> FinancePlanExecuteFuture<'a> {
            self.seen.lock().unwrap().push((
                request.kind.to_owned(),
                request.sql.to_owned(),
                request.values.to_vec(),
            ));
            let deny = self.deny;
            Box::pin(async move {
                if deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                if request.sql.starts_with("SELECT") {
                    Ok(json!({"rows": [{"id": "policy-1", "company_id": "company-1"}]}))
                } else {
                    Ok(json!({"affected": 1}))
                }
            })
        }
    }

    fn executor_state(
        backend: Arc<FakeBackend>,
        seen: Arc<Mutex<Vec<(String, String, Vec<Value>)>>>,
        deny: bool,
    ) -> Arc<FinanceOwnerWriteHttpState> {
        let executor: Arc<dyn FinancePlanExecutePort> = Arc::new(ProbeExecutor { seen, deny });
        state_with_executor(target(backend), Some(executor))
    }

    #[tokio::test]
    async fn executor_present_reads_return_statements_with_executed_rows() {
        let backend = Arc::new(FakeBackend::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mounted = executor_state(backend.clone(), seen.clone(), false);
        let response = plan_read(
            State(mounted),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-1","policy-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::OK);
        let payload: Value = serde_json::from_str(&text).unwrap();
        let expected =
            crate::adapters::native_finance_read_sql::read_statement("finance_rd_asset_policy_row")
                .expect("registered read")
                .sql;
        assert_eq!(payload["data"]["statements"][0]["sql"], expected);
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            serde_json::json!(["company-1", "policy-1"])
        );
        assert!(payload["data"].get("sql").is_none());
        assert!(payload["data"].get("values").is_none());
        assert_eq!(payload["data"]["rows"][0]["id"], "policy-1");
        assert_eq!(payload["data"]["rows"][0]["company_id"], "company-1");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, "finance_rd_asset_policy_row");
        assert_eq!(seen[0].1, expected);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn executor_present_guard_and_lock_return_statements_with_executed() {
        let backend = Arc::new(FakeBackend::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mounted = executor_state(backend.clone(), seen.clone(), false);
        let response = plan_read(
            State(mounted.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-guard"),
                r#"{"kind":"finance_guard_commerce_fulfillment_invoiced","values":["fulfillment-1",3],"operation":"finance.order.fulfill"}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::OK);
        let payload: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(payload["data"]["affected"], 1);
        assert_eq!(payload["data"]["statements"][0]["values"][2], "fulfillment-1");
        let response = plan_lock(
            State(mounted),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_lock_charts_dimensions_share","values":[]}"#,
            ),
        )
        .await;
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::OK);
        let payload: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(payload["data"]["kind"], "finance_lock_charts_dimensions_share");
        assert_eq!(payload["data"]["affected"], 1);
        assert!(payload["data"]["statements"][0]["sql"].as_str().is_some_and(|sql| sql.contains("LOCK TABLE")));
        assert!(payload["data"].get("sql").is_none());
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].0, "finance_guard_commerce_fulfillment_invoiced");
        assert_eq!(seen[0].2[0], "owner-key-guard");
        assert_eq!(seen[0].2[1], "finance.order.fulfill");
        assert_eq!(seen[0].2[2], "fulfillment-1");
        assert_eq!(seen[0].2[3], 3);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn company_bind_positions_match_equality_binds_only() {
        assert_eq!(
            plan_company_binds(
                "finance_rd_asset_policy_row",
                "SELECT * FROM t WHERE company_id=? AND id=?"
            ),
            [0]
        );
        assert_eq!(
            plan_company_binds("x", "SELECT * FROM t c WHERE c.company_id = ? AND c.id=?"),
            [0]
        );
        assert_eq!(
            plan_company_binds("x", "SELECT * FROM t WHERE company_id IN (?,?)"),
            [0, 1]
        );
        assert_eq!(
            plan_company_binds("x", "SELECT * FROM t WHERE t.company_id IN ( ? , ? ) AND id=?"),
            [0, 1]
        );
        assert_eq!(plan_company_binds("x", "SELECT 1 FROM t WHERE ?<>t.company_id"), [0]);
        assert!(plan_company_binds("x", "SELECT * FROM t WHERE status IN (?,?)").is_empty());
        assert_eq!(
            plan_company_binds("x", "SELECT '?' , company_id=?"),
            [0]
        );
        assert_eq!(
            plan_company_binds(
                "x",
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (EXISTS(SELECT 1 FROM t WHERE id=? AND company_id=? AND version=?)) THEN 1 ELSE 0 END)"
            ),
            [3]
        );
        assert_eq!(
            plan_company_binds(
                "finance_rd_sales_document_number_rc",
                "SELECT erpx_sales_document_number(?,'RC',?) number"
            ),
            [0]
        );
        assert_eq!(
            plan_company_binds(
                "finance_rd_document_legacy_field_journal",
                "SELECT erpx_finance_field_journal_owned(?,?) AS native"
            ),
            [1]
        );
        assert_eq!(
            plan_company_binds(
                "x",
                "WITH scope AS(SELECT ?::text company_id,?::text package_id) SELECT * FROM t,scope WHERE t.company_id=scope.company_id"
            ),
            [0]
        );
        assert_eq!(
            plan_company_binds("x", "SELECT 1 FROM t WHERE t.company_id<>? AND t.id=?"),
            [0]
        );
        assert_eq!(
            plan_company_binds("x", "SELECT 1 FROM t WHERE t.company_id!=?"),
            [0]
        );
        assert_eq!(
            plan_company_binds(
                "finance_rd_group_entities_pair",
                "SELECT * FROM finance_group_entities WHERE holding_id=? AND company_id IN (?,?)"
            ),
            [1, 2]
        );
    }

    #[test]
    fn company_unchecked_fails_closed_for_undetected_binds() {
        assert!(plan_company_unchecked(
            "x",
            "SELECT * FROM t WHERE company_id = ANY(?)"
        ));
        assert!(plan_company_unchecked(
            "x",
            "SELECT 1 FROM t WHERE company_id IS NOT DISTINCT FROM ?"
        ));
        assert!(plan_company_unchecked(
            "x",
            "SELECT * FROM t WHERE company_id ~ ?"
        ));
        assert!(plan_company_unchecked(
            "x",
            "SELECT * FROM t WHERE company_id BETWEEN ? AND ?"
        ));
        assert!(plan_company_unchecked(
            "x",
            "SELECT * FROM t WHERE company_id::text = ?"
        ));
        assert!(!plan_company_unchecked(
            "x",
            "SELECT company_id FROM t WHERE id=?"
        ));
        assert!(!plan_company_unchecked(
            "x",
            "SELECT * FROM t i JOIN u ON i.company_id=u.company_id WHERE i.id=?"
        ));
        assert!(!plan_company_unchecked(
            "x",
            "SELECT * FROM t WHERE company_id IN (SELECT company_id FROM u WHERE id=?)"
        ));
        assert!(!plan_company_unchecked(
            "x",
            "SELECT * FROM t WHERE company_id IN (SELECT company_id FROM u WHERE company_id=?)"
        ));
        assert!(plan_company_unchecked(
            "x",
            "SELECT * FROM t WHERE company_id IN (SELECT company_id FROM u WHERE company_id=ANY(?))"
        ));
        assert!(plan_company_unchecked(
            "x",
            "SELECT * FROM t WHERE company_id IN (SELECT company_id FROM u WHERE company_id::text=?)"
        ));
        assert!(!plan_company_unchecked(
            "x",
            "SELECT * FROM t WHERE company_id IN ((SELECT company_id FROM u WHERE id=?))"
        ));
        assert!(!plan_company_unchecked(
            "x",
            "SELECT * FROM t WHERE company_id IN (WITH s AS (SELECT company_id FROM u) SELECT company_id FROM s WHERE id=?)"
        ));
        assert!(plan_company_unchecked(
            "x",
            "SELECT * FROM t WHERE company_id=? AND u.company_id = ANY(?)"
        ));
        assert!(!plan_company_unchecked(
            "x",
            "SELECT * FROM t WHERE company_id IN (?,?)"
        ));
        assert!(!plan_company_unchecked(
            "x",
            "SELECT * FROM t WHERE company_id=? AND id=?"
        ));
        assert!(!plan_company_unchecked(
            "x",
            "SELECT source_company_id,target_company_id FROM t WHERE holding_id=?"
        ));
        assert!(!plan_company_unchecked(
            "x",
            "SELECT \"company_id\" FROM t WHERE id=?"
        ));
        assert!(!plan_company_unchecked(
            "finance_rd_sales_document_number_rc",
            "SELECT erpx_sales_document_number(?,'RC',?)"
        ));
    }

    #[test]
    fn bind_claimed_company_rejects_mismatch_fills_null_and_rejects_unchecked() {
        let mut plan = ResolvedPlan {
            kind: "x".to_owned(),
            sql: "SELECT * FROM t WHERE company_id IN (?,?) AND id=?".to_owned(),
            values: vec![json!("company-9"), json!("company-8"), json!("id-1")],
        };
        let error = bind_claimed_company(&mut plan, Some("company-1")).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FINANCE_ACTOR_SCOPE_MISMATCH");
        let mut plan = ResolvedPlan {
            kind: "x".to_owned(),
            sql: "SELECT * FROM t WHERE company_id IN (?,?) AND id=?".to_owned(),
            values: vec![json!("company-9"), json!("company-9"), json!("id-1")],
        };
        assert_eq!(bind_claimed_company(&mut plan, None).unwrap(), "company-9");
        assert_eq!(
            plan.values,
            vec![json!("company-9"), json!("company-9"), json!("id-1")]
        );
        let mut plan = ResolvedPlan {
            kind: "x".to_owned(),
            sql: "SELECT * FROM t WHERE company_id=? AND id=?".to_owned(),
            values: vec![Value::Null, json!("id-1")],
        };
        assert_eq!(
            bind_claimed_company(&mut plan, Some("company-1")).unwrap(),
            "company-1"
        );
        assert_eq!(plan.values, vec![json!("company-1"), json!("id-1")]);
        let mut plan = ResolvedPlan {
            kind: "x".to_owned(),
            sql: "SELECT * FROM t WHERE company_id=? AND id=?".to_owned(),
            values: vec![Value::Null, json!("id-1")],
        };
        assert_eq!(
            bind_claimed_company(&mut plan, None).unwrap_err().code,
            "FINANCE_ACTOR_SCOPE_MISMATCH"
        );
        let mut plan = ResolvedPlan {
            kind: "x".to_owned(),
            sql: "SELECT * FROM t WHERE company_id = ANY(?)".to_owned(),
            values: vec![json!(["company-9"])],
        };
        let error = bind_claimed_company(&mut plan, Some("company-1")).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FINANCE_ACTOR_SCOPE_MISMATCH");
        let mut plan = ResolvedPlan {
            kind: "x".to_owned(),
            sql: "SELECT * FROM t WHERE company_id ~ ?".to_owned(),
            values: vec![json!("company-9")],
        };
        assert_eq!(
            bind_claimed_company(&mut plan, Some("company-1")).unwrap_err().code,
            "FINANCE_ACTOR_SCOPE_MISMATCH"
        );
    }

    #[tokio::test]
    async fn plan_read_preserves_caller_company_rejects_mismatch_and_fills_guard_parent() {
        let backend = Arc::new(FakeBackend::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mounted = executor_state(backend.clone(), seen.clone(), false);
        let claimed_post = |company: &str, key: Option<&str>, body: &str| {
            let mut builder = Request::builder()
                .method("POST")
                .header("host", "acme.example.test")
                .header("content-type", "application/json")
                .header("origin", "https://acme.example.test")
                .header("x-erpx-context-company", company);
            if let Some(key) = key {
                builder = builder.header("idempotency-key", key);
            }
            builder.body(Body::from(body.to_owned())).unwrap()
        };
        let response = plan_read(
            State(mounted.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-2","policy-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let response = plan_read(
            State(mounted.clone()),
            Path("acme".into()),
            claimed_post(
                "company-1",
                None,
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-2","policy-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let response = plan_read(
            State(mounted.clone()),
            Path("acme".into()),
            claimed_post(
                "company-2",
                Some("owner-key-guard-x"),
                r#"{"kind":"finance_guard_journal_editable","values":["journal-1","company-2",2],"operation":"finance.journal.edit"}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let response = plan_read(
            State(mounted),
            Path("acme".into()),
            claimed_post(
                "company-1",
                Some("owner-key-guard-y"),
                r#"{"kind":"finance_guard_journal_balanced","values":["journal-foreign"],"operation":"finance.journal.post"}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 3);
        assert_eq!(seen[0].2[0], "company-2");
        assert_eq!(seen[0].2[1], "policy-1");
        assert_eq!(seen[1].2[2], "journal-1");
        assert_eq!(seen[1].2[3], "company-2");
        assert!(seen[2].1.contains(
            "EXISTS(SELECT 1 FROM finance_journals WHERE id=? AND company_id=?)"
        ));
        assert_eq!(seen[2].2[2], "journal-foreign");
        assert_eq!(seen[2].2[3], "journal-foreign");
        assert_eq!(seen[2].2[4], "company-1");
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn executor_route_preserves_origin_denial_and_unknown_kind_semantics() {
        let backend = Arc::new(FakeBackend::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mounted = executor_state(backend.clone(), seen.clone(), false);
        let body = r#"{"kind":"finance_rd_asset_policy_row","values":["company-1","policy-1"]}"#;
        let response = plan_read(
            State(mounted.clone()),
            Path("acme".into()),
            post(Some("https://evil.test"), None, body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let response = plan_read(
            State(mounted.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_rd_missing_kind","values":[]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(seen.lock().unwrap().is_empty());
        let denied = executor_state(backend.clone(), seen.clone(), true);
        let response = plan_read(State(denied), Path("acme".into()), post(Some("https://acme.example.test"), None, body)).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(text.contains("PLAN_DENIED"), "{text}");
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn configured_targets_accept_executor_router_variants() {
        let backend = Arc::new(FakeBackend::default());
        let executor: Arc<dyn FinancePlanExecutePort> = Arc::new(ProbeExecutor {
            seen: Arc::new(Mutex::new(Vec::new())),
            deny: false,
        });
        assert!(owner_write_router_with_plan_executor(
            vec![target(backend.clone())],
            Some(executor.clone()),
        )
        .is_ok());
        assert!(command_plan_router_with_plan_executor(
            vec![target(backend.clone())],
            Some(executor),
        )
        .is_ok());
        assert!(command_plan_router(vec![target(backend)]).is_ok());
    }

    #[tokio::test]
    async fn executor_route_rejects_oversized_and_composite_values_before_execution() {
        let backend = Arc::new(FakeBackend::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mounted = executor_state(backend.clone(), seen.clone(), false);
        let oversized = format!(
            "{{\"kind\":\"finance_rd_asset_policy_row\",\"values\":[\"company-1\",\"{}\"]}}",
            "\u{1F600}".repeat(8193)
        );
        let response = plan_read(
            State(mounted.clone()),
            Path("acme".into()),
            post(Some("https://acme.example.test"), None, &oversized),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let response = plan_read(
            State(mounted.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-1",["policy-1"]]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let response = plan_lock(
            State(mounted),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_lock_charts_dimensions_share","values":[{"x":1}]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(seen.lock().unwrap().is_empty());
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn write_batch_preserves_exact_values_at_body_limit_and_rejects_over_limit_before_execution()
     {
        let backend = Arc::new(FakeBackend::default());
        let state = state(target(backend.clone()));
        let emoji = "\u{1f600}";
        let mut values = Vec::new();
        for index in 0..500 {
            values.extend([
                json!("company-1"),
                json!(emoji.repeat(50)),
                json!(format!("{index}:{}", emoji.repeat(98))),
                json!(emoji.repeat(50)),
                json!("2026-11-01"),
                json!("USD"),
                json!(2),
                json!("1"),
                json!("1"),
                Value::Null,
                json!(false),
                json!(1_000_000_000_000_i64),
            ]);
        }
        let body =
            json!({"kind": "money_snapshot_batch_insert", "values": values.clone()}).to_string();
        assert!(body.len() <= BODY_LIMIT);
        let response = write(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-batch500"),
                &body,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let amount = {
            let captured = backend.values.lock().unwrap();
            assert_eq!(captured.len(), 1);
            assert_eq!(captured[0], values);
            captured[0]
                .iter()
                .skip(7)
                .step_by(12)
                .map(|value| value.as_str().unwrap().parse::<i64>().unwrap())
                .sum::<i64>()
        };
        assert_eq!(amount, 500);
        let thai = "\u{0e01}";
        let encoded = vec![
            json!("company-1"),
            json!(thai.repeat(100)),
            json!(format!("0:{}", "\u{1}".repeat(190))),
            json!(emoji.repeat(50)),
            json!("2026-11-01"),
            json!("USD"),
            json!(2),
            json!("10700"),
            json!("297"),
            Value::Null,
            json!(false),
            json!(1_000_000_000_000_i64),
        ];
        let body =
            json!({"kind": "money_snapshot_batch_insert", "values": encoded.clone()}).to_string();
        let response = write(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-batchenc"),
                &body,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(backend.values.lock().unwrap()[1], encoded);
        let mut pad_values: Vec<Value> = Vec::new();
        let mut pad_body = json!({"kind": "finance_stmt_1", "values": []}).to_string();
        while pad_body.len() < BODY_LIMIT {
            let take = (BODY_LIMIT - pad_body.len()).saturating_sub(3).min(8_000);
            assert!(take > 0);
            pad_values.push(json!("a".repeat(take)));
            pad_body = json!({"kind": "finance_stmt_1", "values": pad_values.clone()}).to_string();
        }
        assert_eq!(pad_body.len(), BODY_LIMIT);
        let response = write(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-exactlimit"),
                &pad_body,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let mut over_body = pad_body;
        over_body.push(' ');
        assert_eq!(over_body.len(), BODY_LIMIT + 1);
        let response = write(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-overlimit"),
                &over_body,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let response = write(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-lone01"),
                r#"{"kind":"money_snapshot_batch_insert","values":["bad\ud800id"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [
                (
                    "money_snapshot_batch_insert".to_owned(),
                    "owner-key-batch500".to_owned()
                ),
                (
                    "money_snapshot_batch_insert".to_owned(),
                    "owner-key-batchenc".to_owned()
                ),
                (
                    "finance_stmt_1".to_owned(),
                    "owner-key-exactlimit".to_owned()
                ),
            ]
        );
        assert_eq!(backend.values.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn write_without_validated_actor_fails_closed() {
        let backend = Arc::new(FakeBackend::default());
        let denied = state_with_actor(
            target(backend.clone()),
            None,
            Arc::new(DenyFinanceActorContext),
        );
        let response = write(
            State(denied),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-deny-01"),
                r#"{"kind":"finance_stmt_1","values":[1,"id"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let read_only = state_with_actor(
            target(backend.clone()),
            None,
            crate::adapters::finance_actor_context::static_actor(
                "company-1",
                None,
                None,
                &["finance.read"],
            ),
        );
        let response = write(
            State(read_only),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-readonly"),
                r#"{"kind":"finance_stmt_1","values":[1,"id"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn write_with_mismatched_company_header_fails_closed() {
        let backend = Arc::new(FakeBackend::default());
        let mounted = state(target(backend.clone()));
        let request = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("content-type", "application/json")
            .header("origin", "https://acme.example.test")
            .header("idempotency-key", "owner-key-mismatch")
            .header("x-erpx-context-company", "company-2")
            .body(Body::from(r#"{"kind":"finance_stmt_1","values":[1,"id"]}"#.to_owned()))
            .unwrap();
        let response = write(State(mounted), Path("acme".into()), request).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(backend.seen.lock().unwrap().is_empty());
    }
}
