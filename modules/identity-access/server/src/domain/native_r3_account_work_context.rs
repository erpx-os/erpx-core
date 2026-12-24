//! Native parity for the account work-context decision
//! (`GET /api/v1/account/work-context` application logic).
//!
//! Source ported byte-for-byte (read-only reference):
//! `application/account-work-context.ts` — `createAccountWorkContext`.
//! Pure helpers are reused from the owner ports in
//! `adapters/native_r3_quick_access_ports.rs` (`safe_return_path` from
//! `domain/access-problem.ts`, `parse_holding_workspace` from
//! `workspace.ts`); this module adds no second copy of either rule.
//! Transport (query guards, envelope, company cookie) stays in
//! `adapters/account_entry_http.rs` and
//! `adapters/native_r3_account_work_context.rs`; session, choices,
//! platform context, account access, selection storage and assignment
//! choices stay behind [`WorkContextPorts`], bound by composition.
//!
//! Error-encoding contract for ports (mirrors the TypeScript ports):
//! an `ApiError` arrives as kind + code + message; a bare
//! `Error('TOKEN')` arrives with `code == message == 'TOKEN'`. The
//! decision branches below consume exactly those fields, in the same
//! order as the TypeScript catches.
use crate::adapters::native_r3_quick_access_ports::{
    WorkspaceScope, parse_holding_workspace, safe_return_path,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};
use std::future::Future;
use std::pin::Pin;
use url::Url;

/// Port future alias (same shape as the entry-router futures).
pub type WorkContextFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Validated work-context query (`from` required, `companyId` optional).
#[derive(Clone, Debug)]
pub struct WorkContextInput {
    pub from: String,
    pub company_id: Option<String>,
}

/// `currentSession()` facts the decision reads: the user triple only.
#[derive(Clone, Debug)]
pub struct SessionUser {
    pub id: String,
    pub name: String,
    pub email: String,
}

/// `requirePlatformContext()` facts the decision reads.
#[derive(Clone, Debug)]
pub struct PlatformFacts {
    pub user_id: String,
    pub assignment_id: String,
    pub assignments: Vec<Value>,
}

/// Resolved workspace scope (`ResolvedWorkspaceScope` minus presentation
/// fields the decision never reads: names and slugs).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResolvedScope {
    Platform,
    Holding {
        holding_id: String,
        holding_slug: String,
        company_id: String,
    },
    Branch {
        holding_id: String,
        holding_slug: String,
        company_id: String,
        branch_id: String,
    },
    Department {
        holding_id: String,
        holding_slug: String,
        company_id: String,
        branch_id: Option<String>,
        department_id: String,
    },
}

impl ResolvedScope {
    pub fn holding_id(&self) -> Option<&str> {
        match self {
            Self::Platform => None,
            Self::Holding { holding_id, .. }
            | Self::Branch { holding_id, .. }
            | Self::Department { holding_id, .. } => Some(holding_id),
        }
    }

    pub fn holding_slug(&self) -> Option<&str> {
        match self {
            Self::Platform => None,
            Self::Holding { holding_slug, .. }
            | Self::Branch { holding_slug, .. }
            | Self::Department { holding_slug, .. } => Some(holding_slug),
        }
    }

    pub fn company_id(&self) -> Option<&str> {
        match self {
            Self::Platform => None,
            Self::Holding { company_id, .. }
            | Self::Branch { company_id, .. }
            | Self::Department { company_id, .. } => Some(company_id),
        }
    }

    /// Branch node the scope carries: outer `None` = the scope kind has
    /// no branch field (platform), inner value mirrors the TypeScript
    /// `branchId` (string, or string-or-null on department scopes).
    fn branch_node(&self) -> Option<Option<String>> {
        match self {
            Self::Platform => None,
            Self::Holding { .. } => Some(None),
            Self::Branch { branch_id, .. } => Some(Some(branch_id.clone())),
            Self::Department { branch_id, .. } => Some(branch_id.clone()),
        }
    }
}

/// `requireAccountAccess()` facts the decision reads.
#[derive(Clone, Debug)]
pub struct AccountAccessFacts {
    pub session_id: String,
    pub user_id: String,
    pub expires_at: i64,
    pub scope: ResolvedScope,
    pub assignments: Vec<Value>,
}

/// Selection initialization input (built from the access facts).
/// The holding identity and requested branch/department slugs ride
/// along so the owner selection port can re-resolve the exact
/// structural workspace on the Holding write pool, as the TypeScript
/// adapter did from `access.scope.holdingId` + the request headers.
#[derive(Clone, Debug)]
pub struct SelectionInput {
    pub session_id: String,
    pub user_id: String,
    pub company_id: String,
    pub expires_at: i64,
    pub holding_id: String,
    pub holding_slug: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
}

/// `ActiveWorkSelection` fields the decision reads (`assignment_id` and
/// `assignment_version` are nullable in the store row).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActiveSelection {
    pub assignment_id: Option<String>,
    pub assignment_version: Option<i64>,
    pub revision: i64,
    pub expires_at: i64,
}

/// Composition-bound ports, one per TypeScript `AccountContextPorts`
/// member. Headers are the ambient request headers the TypeScript
/// ports read globally; `now` is passed to the decision explicitly.
pub trait WorkContextPorts: Send + Sync {
    fn session<'a>(&'a self, headers: &'a HeaderMap) -> WorkContextFuture<'a, SessionUser>;
    fn choices<'a>(&'a self, headers: &'a HeaderMap) -> WorkContextFuture<'a, Vec<Value>>;
    fn manage<'a>(&'a self, headers: &'a HeaderMap) -> WorkContextFuture<'a, bool>;
    fn platform<'a>(&'a self, headers: &'a HeaderMap) -> WorkContextFuture<'a, PlatformFacts>;
    fn access<'a>(
        &'a self,
        headers: &'a HeaderMap,
        scope: &'a WorkspaceScope,
        company_id: Option<&'a str>,
    ) -> WorkContextFuture<'a, AccountAccessFacts>;
    fn selection<'a>(
        &'a self,
        headers: &'a HeaderMap,
        input: &'a SelectionInput,
        assignments: &'a [Value],
        eligible: &'a [Value],
    ) -> WorkContextFuture<'a, Option<ActiveSelection>>;
    fn assignment_choices<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_id: &'a str,
        assignment_id: &'a str,
    ) -> WorkContextFuture<'a, Vec<Value>>;
}

fn invalid_workspace() -> BusinessError {
    BusinessError::invalid("INVALID_WORKSPACE", "Use the current workspace page.")
}

fn is_bare_forbidden(error: &BusinessError) -> bool {
    // TypeScript: `error instanceof Error && error.message === 'FORBIDDEN'`.
    error.message == "FORBIDDEN"
}

fn manage_is_swallowed(error: &BusinessError) -> bool {
    // TypeScript `manageAvailable`: an ApiError with status 401/403
    // (kind Unauthenticated/Forbidden here), or a bare FORBIDDEN error.
    matches!(
        error.kind,
        FailureKind::Unauthenticated | FailureKind::Forbidden
    ) || is_bare_forbidden(error)
}

/// Access-catch code list from `createAccountWorkContext`.
const ACCESS_PROBLEM_CODES: [&str; 5] = [
    "FORBIDDEN",
    "COMPANY_REQUIRED",
    "HOLDING_NOT_FOUND",
    "WORKSPACE_NOT_FOUND",
    "INVALID_ORGANIZATION_LINEAGE",
];

fn value_text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// Assignment `scopeNodeId` as the TypeScript strict-equality operand:
/// outer `None` = a present non-string value (never strictly equal to a
/// string-or-null scope node), inner mirrors string-or-null.
fn assignment_node(value: &Value) -> Option<Option<String>> {
    match value.get("scopeNodeId") {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(text)) => Some(Some(text.clone())),
        Some(_) => None,
    }
}

/// Exact port of `assignmentApplies` (`domain/workspace-access.ts`)
/// over the serialized assignment wire shape.
pub fn assignment_applies(assignment: &Value, scope: &ResolvedScope) -> bool {
    // Strict equality: a missing/null company never equals the scope
    // company string (and a platform scope has no company at all).
    let company_matches = matches!(
        (value_text(assignment, "companyId"), scope.company_id()),
        (Some(assignment_company), Some(scope_company))
            if assignment_company == scope_company
    );
    if !company_matches {
        return false;
    }
    let scope_kind = value_text(assignment, "scopeKind");
    if scope_kind == Some("holding") {
        return true;
    }
    if matches!(scope, ResolvedScope::Holding { .. }) {
        return false;
    }
    if scope_kind == Some("branch") {
        return match (assignment_node(assignment), scope.branch_node()) {
            (Some(node), Some(scope_node)) => node == scope_node,
            _ => false,
        };
    }
    match scope {
        ResolvedScope::Department { department_id, .. } => {
            assignment_node(assignment) == Some(Some(department_id.clone()))
        }
        _ => false,
    }
}

/// Exact port of `currentChoice` for a resolved scope.
pub fn current_choice(scope: &ResolvedScope) -> Value {
    match scope {
        ResolvedScope::Platform => json!({ "kind": "platform" }),
        ResolvedScope::Holding {
            holding_slug,
            company_id,
            ..
        } => json!({
            "kind": "holding",
            "holdingSlug": holding_slug,
            "companyId": company_id,
        }),
        ResolvedScope::Branch {
            holding_slug,
            company_id,
            branch_id,
            ..
        } => json!({
            "kind": "branch",
            "holdingSlug": holding_slug,
            "companyId": company_id,
            "branchId": branch_id,
        }),
        ResolvedScope::Department {
            holding_slug,
            company_id,
            branch_id,
            department_id,
            ..
        } => json!({
            "kind": "department",
            "holdingSlug": holding_slug,
            "companyId": company_id,
            "branchId": branch_id,
            "departmentId": department_id,
        }),
    }
}

/// Strict `decodeURIComponent` for one pathname segment: malformed
/// percent escapes and malformed UTF-8 are the TypeScript URIError
/// cases, reported as INVALID_WORKSPACE by the caller.
fn decode_uri_segment(segment: &str) -> Result<String, BusinessError> {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = segment
                .get(index + 1..index + 3)
                .ok_or_else(invalid_workspace)?;
            let byte = u8::from_str_radix(hex, 16).map_err(|_| invalid_workspace())?;
            out.push(byte);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| invalid_workspace())
}

/// `new URL(from, base).pathname` split/filter/decode, in TypeScript
/// order (the scaffold exists before this can fail).
fn decoded_parts(from: &str) -> Result<Vec<String>, BusinessError> {
    let url =
        Url::parse(&format!("https://erpx.invalid{from}")).map_err(|_| invalid_workspace())?;
    url.path()
        .split('/')
        .filter(|part| !part.is_empty())
        .map(decode_uri_segment)
        .collect()
}

fn internal_error() -> BusinessError {
    // Contract breach guard (access facts must carry a holding scope);
    // the entry router maps this code to HTTP 500.
    BusinessError::invalid("INTERNAL_ERROR", "The request could not be completed.")
}

fn value_int(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        value
            .as_u64()
            .and_then(|number| i64::try_from(number).ok())
            .or_else(|| {
                value.as_f64().and_then(|number| {
                    if number.fract() == 0.0
                        && number >= i64::MIN as f64
                        && number <= i64::MAX as f64
                    {
                        Some(number as i64)
                    } else {
                        None
                    }
                })
            })
    })
}

/// Strict-equality version match: `null === null` matches, an absent
/// version (`undefined`) never strictly equals anything.
fn version_matches(assignment: &Value, selection_version: Option<i64>) -> bool {
    match (assignment.get("version"), selection_version) {
        (Some(Value::Null), None) => true,
        (Some(version), Some(wanted)) => value_int(version) == Some(wanted),
        _ => false,
    }
}

fn find_selected<'a>(assignments: &'a [Value], selection: &ActiveSelection) -> Option<&'a Value> {
    let wanted_id = selection.assignment_id.as_deref()?;
    assignments.iter().find(|assignment| {
        value_text(assignment, "id") == Some(wanted_id)
            && version_matches(assignment, selection.assignment_version)
    })
}

/// The `selected`-but-not-eligible choice narrowing, verbatim.
fn narrowed_choices(choices: &[Value], scope: &ResolvedScope, scoped: &[Value]) -> Vec<Value> {
    let company_choices: Vec<Value> = scoped
        .iter()
        .flat_map(|choice| {
            if value_text(choice, "kind") == Some("holding") {
                choice
                    .get("companies")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
            } else {
                Vec::new()
            }
        })
        .collect();
    choices
        .iter()
        .filter_map(|choice| {
            let narrowed = if value_text(choice, "kind") == Some("holding")
                && value_text(choice, "holdingSlug") == scope.holding_slug()
            {
                let mut choice = choice.clone();
                let companies = choice
                    .get("companies")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let kept: Vec<Value> = companies
                    .into_iter()
                    .flat_map(|company| {
                        let company_id = value_text(&company, "id");
                        if company_id.is_some() && company_id == scope.company_id() {
                            company_choices
                                .iter()
                                .filter(|item| value_text(item, "id") == company_id)
                                .cloned()
                                .collect::<Vec<Value>>()
                        } else {
                            vec![company]
                        }
                    })
                    .collect();
                if let Some(object) = choice.as_object_mut() {
                    object.insert("companies".to_owned(), Value::Array(kept));
                }
                choice
            } else {
                choice.clone()
            };
            let keep = value_text(&narrowed, "kind") == Some("platform")
                || narrowed
                    .get("companies")
                    .and_then(Value::as_array)
                    .is_some_and(|companies| !companies.is_empty());
            keep.then_some(narrowed)
        })
        .collect()
}

fn problem(code: &str, message: &str) -> Value {
    json!({ "code": code, "message": message })
}

fn work_role_unavailable() -> Value {
    problem(
        "WORK_ROLE_UNAVAILABLE",
        "Your selected role cannot open this workspace. Choose an available workspace or role.",
    )
}

/// Mutable scaffold mirroring the TypeScript `result` object; every
/// return path is one `finish` call over it.
struct Draft {
    user_id: String,
    user_name: String,
    user_email: String,
    from: String,
    requires_workspace_selection: bool,
    choices: Vec<Value>,
    can_manage_erpx: bool,
    assignments: Vec<Value>,
    assignment_id: Option<String>,
    revision: i64,
    current: Option<Value>,
}

impl Draft {
    fn finish(
        &self,
        status: &str,
        same_workspace: bool,
        can_use_workspace: bool,
        requires_workspace_selection: bool,
        context: Option<Value>,
        problem: Option<Value>,
    ) -> Value {
        let mut object = Map::new();
        object.insert(
            "user".to_owned(),
            json!({
                "id": self.user_id,
                "name": self.user_name,
                "email": self.user_email,
            }),
        );
        object.insert("from".to_owned(), Value::String(self.from.clone()));
        object.insert("status".to_owned(), Value::String(status.to_owned()));
        object.insert("sameWorkspace".to_owned(), json!(same_workspace));
        object.insert("canUseWorkspace".to_owned(), json!(can_use_workspace));
        object.insert(
            "requiresWorkspaceSelection".to_owned(),
            json!(requires_workspace_selection),
        );
        object.insert("choices".to_owned(), Value::Array(self.choices.clone()));
        if let Some(current) = &self.current {
            object.insert("current".to_owned(), current.clone());
        }
        object.insert("canManageErpx".to_owned(), json!(self.can_manage_erpx));
        object.insert(
            "assignments".to_owned(),
            Value::Array(self.assignments.clone()),
        );
        object.insert(
            "assignmentId".to_owned(),
            match &self.assignment_id {
                Some(id) => Value::String(id.clone()),
                None => Value::Null,
            },
        );
        object.insert("revision".to_owned(), json!(self.revision));
        object.insert("context".to_owned(), context.unwrap_or(Value::Null));
        if let Some(problem) = problem {
            object.insert("problem".to_owned(), problem);
        }
        Value::Object(object)
    }

    fn recovery_status(&self) -> &'static str {
        if self.requires_workspace_selection {
            "workspace-required"
        } else {
            "forbidden"
        }
    }
}

/// Exact port of the `createAccountWorkContext` returned handler.
/// `now_ms` is the TypeScript `ports.now()` (`Date.now()`).
pub async fn resolve_work_context(
    ports: &dyn WorkContextPorts,
    headers: &HeaderMap,
    input: &WorkContextInput,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    let from = safe_return_path(Some(input.from.as_str())).ok_or_else(invalid_workspace)?;
    let session = ports.session(headers).await?;
    let choices = ports.choices(headers).await?;
    let can_manage_erpx = match ports.manage(headers).await {
        Ok(value) => value,
        Err(error) if manage_is_swallowed(&error) => false,
        Err(error) => return Err(error),
    };
    let mut draft = Draft {
        requires_workspace_selection: !choices.is_empty() || can_manage_erpx,
        choices,
        can_manage_erpx,
        user_id: session.id,
        user_name: session.name,
        user_email: session.email,
        from,
        assignments: Vec::new(),
        assignment_id: None,
        revision: 0,
        current: None,
    };
    let parts = decoded_parts(&draft.from)?;
    if parts.first().map(String::as_str) == Some("platform") {
        draft.current = Some(json!({ "kind": "platform" }));
        return match ports.platform(headers).await {
            Ok(actor) => {
                draft.assignments = actor.assignments.clone();
                draft.assignment_id = Some(actor.assignment_id.clone());
                Ok(draft.finish(
                    "ready",
                    true,
                    true,
                    false,
                    Some(json!({
                        "userId": actor.user_id,
                        "companyId": "platform",
                        "assignmentId": actor.assignment_id,
                        "revision": 0,
                    })),
                    None,
                ))
            }
            Err(error) if is_bare_forbidden(&error) => Ok(draft.finish(
                "forbidden",
                false,
                false,
                draft.requires_workspace_selection,
                None,
                Some(problem(
                    "FORBIDDEN",
                    "Your account cannot open this workspace.",
                )),
            )),
            Err(error) => Err(error),
        };
    }
    let holding_slug = parts.get(1).ok_or_else(invalid_workspace)?.clone();
    let segments: Vec<&str> = parts.iter().skip(2).map(String::as_str).collect();
    let parsed = parse_holding_workspace(&holding_slug, &segments);
    if let Some(company_id) = input.company_id.as_deref().filter(|c| !c.is_empty()) {
        // TypeScript truthiness: an empty companyId sets no current.
        draft.current = Some(json!({
            "kind": "holding",
            "holdingSlug": holding_slug,
            "companyId": company_id,
        }));
    }
    let outcome = holding_work(
        ports,
        headers,
        &mut draft,
        &parsed.scope,
        input.company_id.as_deref(),
        now_ms,
    )
    .await;
    match outcome {
        Ok(value) => Ok(value),
        Err(error) => access_catch(error, &draft),
    }
}

/// Holding branch inside the TypeScript try block: every `return`
/// there is an `Ok`; only propagated errors reach the catch mapping.
async fn holding_work(
    ports: &dyn WorkContextPorts,
    headers: &HeaderMap,
    draft: &mut Draft,
    requested: &WorkspaceScope,
    company_id: Option<&str>,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    let access = ports.access(headers, requested, company_id).await?;
    draft.current = Some(current_choice(&access.scope));
    draft.assignments = access.assignments.clone();
    let eligible: Vec<Value> = access
        .assignments
        .iter()
        .filter(|assignment| assignment_applies(assignment, &access.scope))
        .cloned()
        .collect();
    let scope_company_id = access
        .scope
        .company_id()
        .ok_or_else(internal_error)?
        .to_owned();
    let holding_id = access
        .scope
        .holding_id()
        .ok_or_else(internal_error)?
        .to_owned();
    let (branch_slug, department_slug) = match requested {
        WorkspaceScope::Branch { branch_slug, .. } => (Some(branch_slug.clone()), None),
        WorkspaceScope::Department {
            branch_slug,
            department_slug,
            ..
        } => (branch_slug.clone(), Some(department_slug.clone())),
        _ => (None, None),
    };
    let selection_input = SelectionInput {
        session_id: access.session_id.clone(),
        user_id: access.user_id.clone(),
        company_id: scope_company_id.clone(),
        expires_at: access.expires_at,
        holding_id: holding_id.clone(),
        holding_slug: access
            .scope
            .holding_slug()
            .ok_or_else(internal_error)?
            .to_owned(),
        branch_slug,
        department_slug,
    };
    // The TypeScript adapter swallows only WORKSPACE_UNAVAILABLE from
    // selection initialization (`adapters/account-work-context.ts`).
    let selection = match ports
        .selection(headers, &selection_input, &access.assignments, &eligible)
        .await
    {
        Ok(value) => value,
        Err(error) if error.code == "WORKSPACE_UNAVAILABLE" => None,
        Err(error) => return Err(error),
    };
    draft.assignment_id = selection
        .as_ref()
        .and_then(|selection| selection.assignment_id.clone());
    draft.revision = selection.as_ref().map_or(0, |selection| selection.revision);
    let selected = selection
        .as_ref()
        .filter(|selection| selection.expires_at > now_ms)
        .and_then(|selection| find_selected(&access.assignments, selection))
        .cloned();
    if let Some(selected_assignment) = &selected {
        let selected_id = value_text(selected_assignment, "id")
            .ok_or_else(internal_error)?
            .to_owned();
        if assignment_applies(selected_assignment, &access.scope) {
            return Ok(draft.finish(
                "ready",
                true,
                true,
                false,
                Some(json!({
                    "userId": access.user_id,
                    "companyId": scope_company_id,
                    "assignmentId": selected_id,
                    "revision": draft.revision,
                })),
                None,
            ));
        }
        let scoped = ports
            .assignment_choices(headers, &holding_id, &selected_id)
            .await?;
        draft.choices = narrowed_choices(&draft.choices, &access.scope, &scoped);
        draft.requires_workspace_selection = !draft.choices.is_empty() || draft.can_manage_erpx;
        let status = draft.recovery_status();
        let requires = draft.requires_workspace_selection;
        return Ok(draft.finish(
            status,
            false,
            false,
            requires,
            None,
            Some(work_role_unavailable()),
        ));
    }
    if !eligible.is_empty() {
        return Ok(draft.finish(
            "role-required",
            false,
            false,
            false,
            None,
            Some(problem(
                "WORK_ROLE_REQUIRED",
                "Choose an available role for this workspace.",
            )),
        ));
    }
    let status = draft.recovery_status();
    let requires = draft.requires_workspace_selection;
    Ok(draft.finish(
        status,
        false,
        false,
        requires,
        None,
        Some(work_role_unavailable()),
    ))
}

/// Holding catch mapping branch, in TypeScript order.
fn access_catch(error: BusinessError, draft: &Draft) -> Result<Value, BusinessError> {
    if error.kind == FailureKind::Unauthenticated {
        return Err(error);
    }
    if ACCESS_PROBLEM_CODES.contains(&error.code) {
        let status = draft.recovery_status();
        let requires = draft.requires_workspace_selection;
        return Ok(draft.finish(
            status,
            false,
            false,
            requires,
            None,
            Some(problem(
                error.code,
                "Your account cannot open the current workspace. Choose an available workspace or account.",
            )),
        ));
    }
    Err(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const NOW: i64 = 1_700_000_000_000;

    #[derive(Default)]
    struct FakePorts {
        calls: Mutex<Vec<&'static str>>,
        session: Option<Result<SessionUser, BusinessError>>,
        choices: Option<Result<Vec<Value>, BusinessError>>,
        manage: Option<Result<bool, BusinessError>>,
        platform: Option<Result<PlatformFacts, BusinessError>>,
        access: Option<Result<AccountAccessFacts, BusinessError>>,
        selection: Option<Result<Option<ActiveSelection>, BusinessError>>,
        assignment_choices: Option<Result<Vec<Value>, BusinessError>>,
    }

    impl FakePorts {
        fn mark(&self, name: &'static str) {
            self.calls.lock().unwrap().push(name);
        }

        fn seen(&self, name: &str) -> bool {
            self.calls.lock().unwrap().iter().any(|call| *call == name)
        }
    }

    impl WorkContextPorts for FakePorts {
        fn session<'a>(&'a self, _headers: &'a HeaderMap) -> WorkContextFuture<'a, SessionUser> {
            self.mark("session");
            let scripted = self.session.clone().expect("session scripted");
            Box::pin(async move { scripted })
        }

        fn choices<'a>(&'a self, _headers: &'a HeaderMap) -> WorkContextFuture<'a, Vec<Value>> {
            self.mark("choices");
            let scripted = self.choices.clone().expect("choices scripted");
            Box::pin(async move { scripted })
        }

        fn manage<'a>(&'a self, _headers: &'a HeaderMap) -> WorkContextFuture<'a, bool> {
            self.mark("manage");
            let scripted = self.manage.clone().expect("manage scripted");
            Box::pin(async move { scripted })
        }

        fn platform<'a>(&'a self, _headers: &'a HeaderMap) -> WorkContextFuture<'a, PlatformFacts> {
            self.mark("platform");
            let scripted = self.platform.clone().expect("platform scripted");
            Box::pin(async move { scripted })
        }

        fn access<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _scope: &'a WorkspaceScope,
            _company_id: Option<&'a str>,
        ) -> WorkContextFuture<'a, AccountAccessFacts> {
            self.mark("access");
            let scripted = self.access.clone().expect("access scripted");
            Box::pin(async move { scripted })
        }

        fn selection<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _input: &'a SelectionInput,
            _assignments: &'a [Value],
            _eligible: &'a [Value],
        ) -> WorkContextFuture<'a, Option<ActiveSelection>> {
            self.mark("selection");
            let scripted = self.selection.clone().expect("selection scripted");
            Box::pin(async move { scripted })
        }

        fn assignment_choices<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _holding_id: &'a str,
            _assignment_id: &'a str,
        ) -> WorkContextFuture<'a, Vec<Value>> {
            self.mark("assignment_choices");
            let scripted = self
                .assignment_choices
                .clone()
                .expect("assignment_choices scripted");
            Box::pin(async move { scripted })
        }
    }

    fn base() -> FakePorts {
        FakePorts {
            session: Some(Ok(SessionUser {
                id: "u1".to_owned(),
                name: "New account".to_owned(),
                email: "context@example.test".to_owned(),
            })),
            choices: Some(Ok(Vec::new())),
            manage: Some(Ok(false)),
            ..FakePorts::default()
        }
    }

    fn holding_assignment(id: &str, version: i64) -> Value {
        json!({
            "id": id,
            "role": "employee",
            "companyId": "c1",
            "branchId": null,
            "modules": [],
            "scopeKind": "holding",
            "scopeNodeId": null,
            "version": version,
        })
    }

    fn holding_access(assignments: Vec<Value>) -> AccountAccessFacts {
        AccountAccessFacts {
            session_id: "s1".to_owned(),
            user_id: "u1".to_owned(),
            expires_at: NOW + 60_000,
            scope: ResolvedScope::Holding {
                holding_id: "h001".to_owned(),
                holding_slug: "acme".to_owned(),
                company_id: "c1".to_owned(),
            },
            assignments,
        }
    }

    fn holding_choice() -> Value {
        json!({
            "kind": "holding",
            "holdingSlug": "acme",
            "label": "Acme",
            "companies": [{
                "id": "c1",
                "label": "Context company",
                "destination": "/holdings/acme/home",
                "branches": [],
                "departments": [],
            }],
        })
    }

    fn input(from: &str) -> WorkContextInput {
        WorkContextInput {
            from: from.to_owned(),
            company_id: Some("c1".to_owned()),
        }
    }

    async fn resolve(ports: &FakePorts, from: &str) -> Result<Value, BusinessError> {
        resolve_work_context(ports, &HeaderMap::new(), &input(from), NOW).await
    }

    fn selection_for(id: &str, version: i64, revision: i64, expires_at: i64) -> ActiveSelection {
        ActiveSelection {
            assignment_id: Some(id.to_owned()),
            assignment_version: Some(version),
            revision,
            expires_at,
        }
    }

    #[tokio::test]
    async fn unsafe_from_is_rejected_before_session() {
        let ports = base();
        for from in [
            "https://outside.test/holdings/acme/home",
            "//outside.test/holdings/acme/home",
            "/api/v1/holdings/acme/people",
            "/holdings/acme/%2foutside",
        ] {
            let error = resolve(&ports, from).await.unwrap_err();
            assert_eq!(error.code, "INVALID_WORKSPACE", "{from}");
            assert_eq!(error.message, "Use the current workspace page.");
        }
        assert!(!ports.seen("session"));
    }

    #[tokio::test]
    async fn malformed_segment_encoding_is_invalid_workspace_after_session() {
        let ports = base();
        let error = resolve(&ports, "/holdings/acme/%E0%A4%A")
            .await
            .unwrap_err();
        assert_eq!(error.code, "INVALID_WORKSPACE");
        assert!(ports.seen("session"));
    }

    #[tokio::test]
    async fn ready_with_existing_unexpired_selection() {
        let mut ports = base();
        ports.access = Some(Ok(holding_access(vec![
            holding_assignment("a1", 1),
            holding_assignment("a2", 1),
        ])));
        ports.selection = Some(Ok(Some(selection_for("a2", 1, 1, NOW + 1_000))));
        let value = resolve(&ports, "/holdings/acme/people?search=Mali#person-42")
            .await
            .unwrap();
        assert_eq!(value["status"], "ready");
        assert_eq!(value["sameWorkspace"], true);
        assert_eq!(value["canUseWorkspace"], true);
        assert_eq!(value["requiresWorkspaceSelection"], false);
        assert_eq!(value["user"]["id"], "u1");
        assert_eq!(value["assignmentId"], "a2");
        assert_eq!(value["revision"], 1);
        assert_eq!(
            value["context"],
            json!({"userId": "u1", "companyId": "c1", "assignmentId": "a2", "revision": 1})
        );
        assert_eq!(
            value["current"],
            json!({"kind": "holding", "holdingSlug": "acme", "companyId": "c1"})
        );
        assert!(value.get("problem").is_none());
    }

    #[tokio::test]
    async fn role_required_without_selection() {
        let mut ports = base();
        ports.access = Some(Ok(holding_access(vec![
            holding_assignment("a1", 1),
            holding_assignment("a2", 1),
        ])));
        ports.selection = Some(Ok(None));
        let value = resolve(&ports, "/holdings/acme/people").await.unwrap();
        assert_eq!(value["status"], "role-required");
        assert_eq!(value["canUseWorkspace"], false);
        assert_eq!(value["requiresWorkspaceSelection"], false);
        assert_eq!(value["assignmentId"], Value::Null);
        assert_eq!(value["revision"], 0);
        assert_eq!(value["context"], Value::Null);
        assert_eq!(
            value["problem"],
            json!({"code": "WORK_ROLE_REQUIRED", "message": "Choose an available role for this workspace."})
        );
    }

    #[tokio::test]
    async fn expired_selection_keeps_revision_and_asks_for_role() {
        let mut ports = base();
        ports.access = Some(Ok(holding_access(vec![holding_assignment("a1", 1)])));
        // expires_at == now is not > now: the selection is not selected.
        ports.selection = Some(Ok(Some(selection_for("a1", 1, 3, NOW))));
        let value = resolve(&ports, "/holdings/acme/people").await.unwrap();
        assert_eq!(value["status"], "role-required");
        assert_eq!(value["assignmentId"], "a1");
        assert_eq!(value["revision"], 3);
        assert_eq!(value["context"], Value::Null);
    }

    #[tokio::test]
    async fn stale_version_and_absent_version_never_select() {
        let mut ports = base();
        ports.access = Some(Ok(holding_access(vec![holding_assignment("a1", 2)])));
        ports.selection = Some(Ok(Some(selection_for("a1", 1, 1, NOW + 1_000))));
        let value = resolve(&ports, "/holdings/acme/people").await.unwrap();
        assert_eq!(value["status"], "role-required");

        let mut ports = base();
        let mut unversioned = holding_assignment("a1", 1);
        unversioned.as_object_mut().unwrap().remove("version");
        ports.access = Some(Ok(holding_access(vec![unversioned])));
        ports.selection = Some(Ok(Some(ActiveSelection {
            assignment_id: Some("a1".to_owned()),
            assignment_version: None,
            revision: 1,
            expires_at: NOW + 1_000,
        })));
        let value = resolve(&ports, "/holdings/acme/people").await.unwrap();
        // undefined !== null: an absent version never matches.
        assert_eq!(value["status"], "role-required");
    }

    #[tokio::test]
    async fn same_id_newer_ineligible_version_is_not_ready() {
        let mut ports = base();
        let mut current = holding_assignment("a1", 2);
        current["scopeKind"] = json!("branch");
        current["scopeNodeId"] = json!("branch-other");
        ports.access = Some(Ok(holding_access(vec![
            current,
            holding_assignment("a1", 1),
        ])));
        ports.selection = Some(Ok(Some(selection_for("a1", 2, 1, NOW + 1_000))));
        ports.assignment_choices = Some(Ok(Vec::new()));
        let value = resolve(&ports, "/holdings/acme/people").await.unwrap();
        assert_eq!(value["status"], "forbidden");
        assert_eq!(value["canUseWorkspace"], false);
        assert_eq!(value["context"], Value::Null);
        assert_eq!(value["problem"]["code"], "WORK_ROLE_UNAVAILABLE");
        assert_eq!(value["assignmentId"], "a1");
    }

    #[tokio::test]
    async fn workspace_unavailable_selection_is_swallowed() {
        let mut ports = base();
        ports.access = Some(Ok(holding_access(vec![holding_assignment("a1", 1)])));
        ports.selection = Some(Err(BusinessError::invalid(
            "WORKSPACE_UNAVAILABLE",
            "Workspace unavailable.",
        )));
        let value = resolve(&ports, "/holdings/acme/people").await.unwrap();
        assert_eq!(value["status"], "role-required");
        assert_eq!(value["assignmentId"], Value::Null);
    }

    #[tokio::test]
    async fn selected_role_outside_scope_narrows_choices() {
        let mut ports = base();
        let mut other_company = holding_choice();
        other_company["companies"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id": "c2",
                "label": "Another company",
                "destination": "/holdings/acme/home",
                "branches": [],
                "departments": [],
            }));
        ports.choices = Some(Ok(vec![
            other_company,
            json!({"kind": "platform", "label": "Platform"}),
        ]));
        let branch_assignment = json!({
            "id": "b1",
            "role": "employee",
            "companyId": "c1",
            "branchId": "branch-other",
            "modules": [],
            "scopeKind": "branch",
            "scopeNodeId": "branch-other",
            "version": 1,
        });
        ports.access = Some(Ok(AccountAccessFacts {
            session_id: "s1".to_owned(),
            user_id: "u1".to_owned(),
            expires_at: NOW + 60_000,
            scope: ResolvedScope::Department {
                holding_id: "h001".to_owned(),
                holding_slug: "acme".to_owned(),
                company_id: "c1".to_owned(),
                branch_id: Some("branch-1".to_owned()),
                department_id: "dept-1".to_owned(),
            },
            assignments: vec![branch_assignment],
        }));
        ports.selection = Some(Ok(Some(selection_for("b1", 1, 1, NOW + 1_000))));
        ports.assignment_choices = Some(Ok(vec![json!({
            "kind": "holding",
            "holdingSlug": "acme",
            "label": "Acme",
            "companies": [{
                "id": "c1",
                "label": "Context company",
                "branches": [{
                    "kind": "branch",
                    "id": "branch-1",
                    "label": "Branch",
                    "departments": [],
                }],
                "departments": [],
            }],
        })]));
        let value = resolve(&ports, "/holdings/acme/people?view=team#list")
            .await
            .unwrap();
        assert_eq!(value["status"], "workspace-required");
        assert_eq!(value["requiresWorkspaceSelection"], true);
        assert_eq!(value["canUseWorkspace"], false);
        assert_eq!(value["context"], Value::Null);
        assert_eq!(value["revision"], 1);
        assert_eq!(value["assignmentId"], "b1");
        assert_eq!(
            value["current"],
            json!({
                "kind": "department",
                "holdingSlug": "acme",
                "companyId": "c1",
                "branchId": "branch-1",
                "departmentId": "dept-1",
            })
        );
        assert_eq!(
            value["problem"],
            json!({
                "code": "WORK_ROLE_UNAVAILABLE",
                "message": "Your selected role cannot open this workspace. Choose an available workspace or role.",
            })
        );
        let choices = value["choices"].as_array().unwrap();
        assert_eq!(choices.len(), 2);
        let companies = choices[0]["companies"].as_array().unwrap();
        assert_eq!(companies.len(), 2);
        assert!(companies[0].get("destination").is_none());
        assert_eq!(companies[0]["branches"][0]["id"], "branch-1");
        assert_eq!(companies[1]["id"], "c2");
        assert_eq!(choices[1]["kind"], "platform");
    }

    #[tokio::test]
    async fn no_assignments_offers_workspaces_or_forbids() {
        let mut ports = base();
        ports.choices = Some(Ok(vec![holding_choice()]));
        ports.access = Some(Ok(holding_access(Vec::new())));
        ports.selection = Some(Ok(None));
        let value = resolve(&ports, "/holdings/acme/people").await.unwrap();
        assert_eq!(value["status"], "workspace-required");
        assert_eq!(value["requiresWorkspaceSelection"], true);
        assert_eq!(value["choices"], json!([holding_choice()]));
        assert_eq!(value["problem"]["code"], "WORK_ROLE_UNAVAILABLE");

        let mut ports = base();
        ports.access = Some(Ok(holding_access(Vec::new())));
        ports.selection = Some(Ok(None));
        let value = resolve(&ports, "/holdings/acme/people").await.unwrap();
        assert_eq!(value["status"], "forbidden");
        assert_eq!(value["requiresWorkspaceSelection"], false);
        assert_eq!(value["assignments"], json!([]));
        assert_eq!(value["context"], Value::Null);
        assert_eq!(value["user"]["id"], "u1");
    }

    #[tokio::test]
    async fn listed_access_codes_return_recovery_problem() {
        let mut ports = base();
        ports.access = Some(Err(BusinessError::new(
            FailureKind::Forbidden,
            "FORBIDDEN",
            "This account cannot use the requested Company.",
        )));
        let value = resolve(&ports, "/holdings/acme/people").await.unwrap();
        assert_eq!(value["status"], "forbidden");
        assert_eq!(
            value["current"],
            json!({"kind": "holding", "holdingSlug": "acme", "companyId": "c1"})
        );
        assert_eq!(
            value["problem"],
            json!({
                "code": "FORBIDDEN",
                "message": "Your account cannot open the current workspace. Choose an available workspace or account.",
            })
        );

        let mut ports = base();
        ports.choices = Some(Ok(vec![holding_choice()]));
        ports.access = Some(Err(BusinessError::new(
            FailureKind::Conflict,
            "COMPANY_REQUIRED",
            "Choose a company.",
        )));
        let value = resolve(&ports, "/holdings/acme/people").await.unwrap();
        assert_eq!(value["status"], "workspace-required");
        assert_eq!(value["problem"]["code"], "COMPANY_REQUIRED");
    }

    #[tokio::test]
    async fn unauthenticated_access_and_session_errors_propagate() {
        let mut ports = base();
        ports.access = Some(Err(BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in again.",
        )));
        let error = resolve(&ports, "/holdings/acme/people").await.unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");

        let mut ports = base();
        ports.session = Some(Err(BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "UNAUTHENTICATED",
        )));
        let error = resolve(&ports, "/holdings/acme/people").await.unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
        assert!(!ports.seen("access"));
    }

    #[tokio::test]
    async fn manage_forbidden_and_unauthenticated_are_swallowed() {
        for error in [
            BusinessError::new(
                FailureKind::Forbidden,
                "MANAGE_ERPX_FORBIDDEN",
                "An ERPX Holding assignment is required.",
            ),
            BusinessError::new(
                FailureKind::Unauthenticated,
                "SESSION_REVOKED",
                "Sign in again.",
            ),
            BusinessError::invalid("FORBIDDEN", "FORBIDDEN"),
        ] {
            let mut ports = base();
            ports.manage = Some(Err(error));
            ports.access = Some(Err(BusinessError::new(
                FailureKind::Forbidden,
                "FORBIDDEN",
                "No access.",
            )));
            let value = resolve(&ports, "/holdings/acme/people").await.unwrap();
            assert_eq!(value["status"], "forbidden");
            assert_eq!(value["canManageErpx"], false);
            assert_eq!(value["requiresWorkspaceSelection"], false);
        }
    }

    #[tokio::test]
    async fn platform_ready_and_bare_forbidden_paths() {
        let platform_assignment = json!({
            "id": "pa1",
            "role": "platform_admin",
            "companyId": null,
            "branchId": null,
            "modules": [],
            "scopeKind": "platform",
            "scopeNodeId": null,
        });
        let mut ports = base();
        ports.platform = Some(Ok(PlatformFacts {
            user_id: "u1".to_owned(),
            assignment_id: "pa1".to_owned(),
            assignments: vec![platform_assignment.clone()],
        }));
        let value = resolve(&ports, "/platform/home").await.unwrap();
        assert_eq!(value["status"], "ready");
        assert_eq!(value["sameWorkspace"], true);
        assert_eq!(value["canUseWorkspace"], true);
        assert_eq!(value["requiresWorkspaceSelection"], false);
        assert_eq!(value["assignmentId"], "pa1");
        assert_eq!(value["revision"], 0);
        assert_eq!(value["current"], json!({"kind": "platform"}));
        assert_eq!(value["assignments"], json!([platform_assignment.clone()]));
        assert_eq!(
            value["context"],
            json!({"userId": "u1", "companyId": "platform", "assignmentId": "pa1", "revision": 0})
        );

        let mut ports = base();
        ports.platform = Some(Err(BusinessError::invalid("FORBIDDEN", "FORBIDDEN")));
        let value = resolve(&ports, "/platform/home").await.unwrap();
        assert_eq!(value["status"], "forbidden");
        assert_eq!(value["current"], json!({"kind": "platform"}));
        assert_eq!(
            value["problem"],
            json!({"code": "FORBIDDEN", "message": "Your account cannot open this workspace."})
        );

        let mut ports = base();
        ports.platform = Some(Err(BusinessError::new(
            FailureKind::Unavailable,
            "PLATFORM_DOWN",
            "Unavailable.",
        )));
        let error = resolve(&ports, "/platform/home").await.unwrap_err();
        assert_eq!(error.code, "PLATFORM_DOWN");
    }

    #[test]
    fn assignment_applies_matches_the_ts_table() {
        let holding_scope = ResolvedScope::Holding {
            holding_id: "h1".to_owned(),
            holding_slug: "acme".to_owned(),
            company_id: "c1".to_owned(),
        };
        let department_scope = ResolvedScope::Department {
            holding_id: "h1".to_owned(),
            holding_slug: "acme".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: Some("br1".to_owned()),
            department_id: "dept1".to_owned(),
        };
        let mut branch_assignment = holding_assignment("x", 1);
        branch_assignment["scopeKind"] = json!("branch");
        branch_assignment["scopeNodeId"] = json!("br1");
        let mut department_assignment = holding_assignment("y", 1);
        department_assignment["scopeKind"] = json!("department");
        department_assignment["scopeNodeId"] = json!("dept1");
        let mut other_company = holding_assignment("z", 1);
        other_company["companyId"] = json!("c2");

        assert!(assignment_applies(
            &holding_assignment("h", 1),
            &holding_scope
        ));
        assert!(!assignment_applies(&branch_assignment, &holding_scope));
        assert!(assignment_applies(&branch_assignment, &department_scope));
        assert!(assignment_applies(
            &department_assignment,
            &department_scope
        ));
        assert!(!assignment_applies(&department_assignment, &holding_scope));
        assert!(!assignment_applies(&other_company, &holding_scope));
        assert!(!assignment_applies(
            &holding_assignment("h", 1),
            &ResolvedScope::Platform
        ));
    }
}
