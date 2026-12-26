use crate::http_scope::{BusinessScopeSlugs, selected_company_target};
use crate::workspace_submission::{FormPort, gated_submit};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use erpx_agent_server::public::workspace_form::{
    PgWorkspaceForm, ValidatedMenuSubmission, WorkspaceFormError, WorkspaceFormRequest,
    WorkspaceFormSubmitRequest,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, CompanyId, FailureKind, HoldingId,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgConnection;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub const SUBMIT_PERMISSION: &str = "workspace.submission.write";
pub const SUBMIT_DESTINATION: &str = "workspace/submission";

const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MAX_ID_CHARS: usize = 180;
const MAX_DEPTH: usize = 32;
const MAX_VALUES: usize = 8192;
const MAX_CONTAINER: usize = 256;
const MAX_TEXT: usize = 8192;
const MAX_CHARS: usize = 1_048_576;
const MAX_JSON_DEPTH: usize = 128;

type Error = PgTransactionError<BusinessError>;

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_SUBMISSION_HTTP_INVALID", message)
}

fn body_invalid() -> BusinessError {
    invalid("Use a valid bounded workspace form submission.")
}

enum Frame {
    Object {
        key: bool,
        seen: BTreeSet<Vec<u16>>,
    },
    Array,
}

fn scan_string(
    source: &str,
    start: usize,
    capture: bool,
) -> Result<(Option<Vec<u16>>, usize), BusinessError> {
    let bytes = source.as_bytes();
    let mut units = if capture { Some(Vec::new()) } else { None };
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => return Ok((units, at + 1)),
            b'\\' => {
                let escaped = *bytes.get(at + 1).ok_or_else(body_invalid)?;
                match escaped {
                    b'u' => {
                        let hex = source.get(at + 2..at + 6).ok_or_else(body_invalid)?;
                        if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                            return Err(body_invalid());
                        }
                        let unit = u16::from_str_radix(hex, 16).map_err(|_| body_invalid())?;
                        if let Some(units) = units.as_mut() {
                            units.push(unit);
                        }
                        at += 6;
                    }
                    b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {
                        if let Some(units) = units.as_mut() {
                            units.push(match escaped {
                                b'b' => 8,
                                b'f' => 12,
                                b'n' => 10,
                                b'r' => 13,
                                b't' => 9,
                                other => u16::from(other),
                            });
                        }
                        at += 2;
                    }
                    _ => return Err(body_invalid()),
                }
            }
            0..=31 => return Err(body_invalid()),
            _ => {
                let character = source[at..].chars().next().ok_or_else(body_invalid)?;
                if let Some(units) = units.as_mut() {
                    let mut pair = [0; 2];
                    units.extend_from_slice(character.encode_utf16(&mut pair));
                }
                at += character.len_utf8();
            }
        }
    }
    Err(body_invalid())
}

fn reject_duplicate_keys(body: &[u8]) -> Result<(), BusinessError> {
    let source = std::str::from_utf8(body).map_err(|_| body_invalid())?;
    let bytes = source.as_bytes();
    let mut stack: Vec<Frame> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => {
                let is_key = matches!(stack.last(), Some(Frame::Object { key: true, .. }));
                let (units, next) = scan_string(source, at, is_key)?;
                at = next;
                if is_key {
                    let units = units.ok_or_else(body_invalid)?;
                    match stack.last_mut() {
                        Some(Frame::Object { key: flag, seen }) => {
                            *flag = false;
                            if !seen.insert(units) {
                                return Err(body_invalid());
                            }
                        }
                        _ => return Err(body_invalid()),
                    }
                }
            }
            b'{' => {
                if stack.len() >= MAX_JSON_DEPTH {
                    return Err(body_invalid());
                }
                stack.push(Frame::Object {
                    key: true,
                    seen: BTreeSet::new(),
                });
                at += 1;
            }
            b'}' => {
                if !matches!(stack.pop(), Some(Frame::Object { .. })) {
                    return Err(body_invalid());
                }
                at += 1;
            }
            b'[' => {
                if stack.len() >= MAX_JSON_DEPTH {
                    return Err(body_invalid());
                }
                stack.push(Frame::Array);
                at += 1;
            }
            b']' => {
                if !matches!(stack.pop(), Some(Frame::Array)) {
                    return Err(body_invalid());
                }
                at += 1;
            }
            b',' => {
                if let Some(Frame::Object { key: flag, .. }) = stack.last_mut() {
                    *flag = true;
                }
                at += 1;
            }
            _ => {
                at += 1;
            }
        }
    }
    Ok(())
}

fn parse_body(body: &[u8]) -> Result<WorkspaceSubmissionRequestDto, BusinessError> {
    reject_duplicate_keys(body)?;
    serde_json::from_slice(body).map_err(|_| body_invalid())
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_SUBMISSION_UNAVAILABLE",
        "The workspace form submission service is unavailable.",
    )
}

fn outcome_unknown() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_SUBMISSION_OUTCOME_UNKNOWN",
        "The workspace form submission outcome is unknown. Retry with the same Idempotency-Key to resolve it.",
    )
}

fn resolve_outcome(error: Error) -> Error {
    match error {
        PgTransactionError::Persistence(persistence)
            if persistence.code == "TRANSACTION_COMMIT_AMBIGUOUS" =>
        {
            PgTransactionError::Business(outcome_unknown())
        }
        other => other,
    }
}

fn submission_error(error: WorkspaceFormError) -> Error {
    match resolve_outcome(error) {
        PgTransactionError::Business(business) => PgTransactionError::Business(business),
        PgTransactionError::Persistence(_) => PgTransactionError::Business(unavailable()),
    }
}

fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_SUBMISSION_SCOPE_REQUIRED",
        "Use the current Company.",
    )
}

fn actor_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_SUBMISSION_ACTOR_FORBIDDEN",
        "Use the authenticated user.",
    )
}

fn pool_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_SUBMISSION_POOL_UNAVAILABLE",
        "Workspace form submission is unavailable for this Company.",
    )
}

fn configuration() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_SUBMISSION_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn submit_access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: WorkPermissionRequirement::Exact(SUBMIT_PERMISSION.into()),
        module: None,
        destination: SUBMIT_DESTINATION.into(),
        api: true,
    }
}

fn require_submit(current: &AuthorizedWorkContext) -> Result<(), BusinessError> {
    current.require_permission(SUBMIT_PERMISSION)
}

fn require_pool(pool: &Option<DatabasePool>) -> Result<DatabasePool, BusinessError> {
    pool.clone().ok_or_else(pool_denied)
}

fn bounded_id(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= MAX_ID_CHARS && !value.chars().any(char::is_control)
}

fn placement(
    branch_id: Option<String>,
    department_id: Option<String>,
) -> Result<(Option<String>, Option<String>), BusinessError> {
    let pair = branch_id.is_some() == department_id.is_some()
        && branch_id.as_deref().map_or(true, bounded_id)
        && department_id.as_deref().map_or(true, bounded_id);
    if !pair {
        return Err(invalid("Provide a bounded scoped workspace placement."));
    }
    Ok((branch_id, department_id))
}

fn bounded_versions(menu: i64, document: i64) -> Result<(), BusinessError> {
    if !(1..=MAX_SAFE).contains(&menu) || !(1..=MAX_SAFE).contains(&document) {
        return Err(invalid("Provide bounded expected workspace versions."));
    }
    Ok(())
}

fn bounded_values(values: &Value) -> Result<(), BusinessError> {
    let Some(object) = values.as_object() else {
        return Err(invalid("Provide a workspace form submission object."));
    };
    if object.len() > MAX_CONTAINER || object.keys().any(|key| !bounded_id(key)) {
        return Err(invalid(
            "Provide bounded workspace form submission fields.",
        ));
    }
    let mut remaining = MAX_VALUES;
    let mut chars = MAX_CHARS;
    let mut walk: Vec<(&Value, usize)> = object.values().map(|value| (value, 1)).collect();
    while let Some((value, depth)) = walk.pop() {
        if depth > MAX_DEPTH || remaining == 0 {
            return Err(invalid(
                "Provide bounded workspace form submission values.",
            ));
        }
        remaining -= 1;
        match value {
            Value::Object(nested) => {
                if nested.len() > MAX_CONTAINER {
                    return Err(invalid(
                        "Provide bounded workspace form submission values.",
                    ));
                }
                for (key, item) in nested {
                    let key_len = key.chars().count();
                    if !bounded_id(key) || chars <= key_len {
                        return Err(invalid(
                            "Provide bounded workspace form submission fields.",
                        ));
                    }
                    chars -= key_len;
                    walk.push((item, depth + 1));
                }
            }
            Value::Array(items) => {
                if items.len() > MAX_CONTAINER {
                    return Err(invalid(
                        "Provide bounded workspace form submission values.",
                    ));
                }
                for item in items {
                    walk.push((item, depth + 1));
                }
            }
            Value::String(text) => {
                let len = text.chars().count();
                if len > MAX_TEXT || chars <= len {
                    return Err(invalid(
                        "Provide bounded workspace form submission values.",
                    ));
                }
                chars -= len;
            }
            _ => {}
        }
    }
    Ok(())
}

fn submit_key(key: &str) -> Result<String, BusinessError> {
    CommandKey::new(key.to_owned())
        .map(|validated| validated.as_str().to_owned())
        .map_err(|_| invalid("Provide a bounded workspace form Idempotency-Key."))
}

fn idempotency_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let key = unique_request_header(headers, "idempotency-key")?
        .ok_or_else(|| invalid("Provide exactly one Idempotency-Key."))?;
    submit_key(key)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReceiptVersion {
    V1,
    V2,
}

fn receipt_version(headers: &HeaderMap) -> Result<ReceiptVersion, BusinessError> {
    match unique_request_header(headers, "x-erpx-receipt-version")? {
        None | Some("1") => Ok(ReceiptVersion::V1),
        Some("2") => Ok(ReceiptVersion::V2),
        Some(_) => Err(invalid("Provide a supported workspace form receipt version.")),
    }
}

fn supplied_context_user(headers: &HeaderMap) -> Result<Option<String>, BusinessError> {
    unique_request_header(headers, "x-erpx-context-user")
        .map(|value| value.map(str::to_owned))
        .map_err(|_| actor_forbidden())
}

fn verify_context_user(supplied: Option<&str>, authenticated: &str) -> Result<(), BusinessError> {
    match supplied {
        None => Ok(()),
        Some(value) if bounded_id(value) && value == authenticated => Ok(()),
        Some(_) => Err(actor_forbidden()),
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkspaceSubmissionRequestDto {
    pub expected_menu_version: i64,
    pub expected_document_version: i64,
    pub values: Value,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSubmissionReceiptDto {
    pub menu_id: String,
    pub company_id: String,
    pub version: i64,
    pub collection: String,
    pub workspace_id: String,
    pub form_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_id: Option<String>,
}

fn receipt(
    validated: &ValidatedMenuSubmission,
    company: &CompanyId,
    workspace_id: &str,
    form_id: &str,
    actor_id: Option<String>,
) -> Result<WorkspaceSubmissionReceiptDto, BusinessError> {
    if validated.company_id != company.as_str() {
        return Err(scope_required());
    }
    if !bounded_id(workspace_id) || !bounded_id(form_id) {
        return Err(invalid("Provide a bounded scoped workspace form request."));
    }
    Ok(WorkspaceSubmissionReceiptDto {
        menu_id: validated.menu_id.clone(),
        company_id: validated.company_id.clone(),
        version: validated.version,
        collection: validated.collection.clone(),
        workspace_id: workspace_id.to_owned(),
        form_id: form_id.to_owned(),
        actor_id,
    })
}

fn approved_scope(
    company: &CompanyId,
    fields: &Option<BTreeSet<String>>,
) -> Option<(String, BTreeSet<String>)> {
    fields
        .as_ref()
        .map(|fields| (company.as_str().to_owned(), fields.clone()))
}

#[derive(Clone, Copy)]
pub struct WorkspaceSubmissionSources;

impl HoldingWorkSourcePreparation for WorkspaceSubmissionSources {
    fn prepare<'c>(
        &'c self,
        _connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

fn validated_workspace(
    mut workspace: HoldingWorkspaceRequest,
    expected_company: &CompanyId,
) -> Result<HoldingWorkspaceRequest, BusinessError> {
    workspace.mutation = true;
    if workspace.company_id != *expected_company {
        return Err(scope_required());
    }
    Ok(workspace)
}

struct Prepared {
    request: WorkspaceFormSubmitRequest,
}

#[derive(Clone)]
pub struct WorkspaceSubmissionHttpService {
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub approved_fields: Option<BTreeSet<String>>,
    pub pool: Option<DatabasePool>,
}

impl WorkspaceSubmissionHttpService {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        company: CompanyId,
        pool: DatabasePool,
    ) -> Self {
        Self {
            authorizer,
            holding,
            company,
            approved_fields: None,
            pool: Some(pool),
        }
    }

    pub fn with_approved_fields(mut self, fields: BTreeSet<String>) -> Self {
        self.approved_fields = Some(fields);
        self
    }

    pub fn company_id(&self) -> &CompanyId {
        &self.company
    }

    fn prepare(
        &self,
        current: &AuthorizedWorkContext,
        workspace_id: &str,
        form_id: &str,
        dto: WorkspaceSubmissionRequestDto,
        idempotency_key: String,
        context_user: Option<String>,
    ) -> Result<Prepared, BusinessError> {
        require_pool(&self.pool)?;
        require_submit(current)?;
        verify_context_user(context_user.as_deref(), current.user_id().as_str())?;
        if current.holding_id() != &self.holding
            || current.selection().workspace().company_id != self.company
        {
            return Err(scope_required());
        }
        let actor_id = current.user_id().as_str().to_owned();
        let selected = current.selection().workspace();
        let (branch_id, department_id) = placement(
            selected.branch_id.as_ref().map(|value| value.as_str().to_owned()),
            selected
                .department_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
        )?;
        if !bounded_id(&actor_id) || !bounded_id(workspace_id) || !bounded_id(form_id) {
            return Err(invalid("Provide a bounded scoped workspace form request."));
        }
        bounded_versions(dto.expected_menu_version, dto.expected_document_version)?;
        bounded_values(&dto.values)?;
        Ok(Prepared {
            request: WorkspaceFormSubmitRequest {
                form: WorkspaceFormRequest {
                    company_id: self.company.as_str().to_owned(),
                    workspace_id: workspace_id.to_owned(),
                    actor_id,
                    form_id: Some(form_id.to_owned()),
                    expected_menu_version: dto.expected_menu_version,
                    expected_document_version: dto.expected_document_version,
                    branch_id,
                    department_id,
                },
                submission: dto.values,
                idempotency_key,
            },
        })
    }

    pub async fn submit<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        workspace_id: String,
        form_id: String,
        dto: WorkspaceSubmissionRequestDto,
        idempotency_key: String,
        context_user: Option<String>,
        version: ReceiptVersion,
    ) -> Result<WorkspaceSubmissionReceiptDto, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let service = self.clone();
        service
            .authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                {
                    let expected = expected_company.clone();
                    move || validated_workspace(workspace()?, &expected)
                },
                submit_access(),
                WorkspaceSubmissionSources,
                {
                    let service = service.clone();
                    move |connection, current| {
                        let service = service.clone();
                        let workspace_id = workspace_id.clone();
                        let form_id = form_id.clone();
                        let dto = dto.clone();
                        let idempotency_key = idempotency_key.clone();
                        let context_user = context_user.clone();
                        let company = service.company.clone();
                        let prepared = service.prepare(
                            current,
                            &workspace_id,
                            &form_id,
                            dto,
                            idempotency_key,
                            context_user,
                        );
                        Box::pin(async move {
                            let prepared = prepared.map_err(PgTransactionError::Business)?;
                            let workspace_id = prepared.request.form.workspace_id.clone();
                            let form_id =
                                prepared.request.form.form_id.clone().unwrap_or_default();
                            let mut port = PgWorkspaceForm::new(&mut *connection);
                            if let Some((approval_company, approval_fields)) =
                                approved_scope(&service.company, &service.approved_fields)
                            {
                                port = port.with_approved_fields(&approval_company, approval_fields);
                            }
                            let validated = gated_submit(&mut port, &prepared.request)
                                .await
                                .map_err(submission_error)?;
                            let actor_id = match version {
                                ReceiptVersion::V2 => {
                                    Some(prepared.request.form.actor_id.clone())
                                }
                                ReceiptVersion::V1 => None,
                            };
                            receipt(&validated, &company, &workspace_id, &form_id, actor_id)
                                .map_err(PgTransactionError::Business)
                        })
                    }
                },
            )
            .await
    }
}

pub struct WorkspaceSubmissionHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub service: Arc<WorkspaceSubmissionHttpService>,
}

pub struct WorkspaceSubmissionRegistration {
    pub host: String,
    pub holding_slug: String,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub approved_fields: Option<BTreeSet<String>>,
    pub pool: DatabasePool,
}

impl WorkspaceSubmissionRegistration {
    pub fn new(
        host: String,
        holding_slug: String,
        holding_id: HoldingId,
        company: CompanyId,
        authorizer: Arc<HoldingWorkAuthorizer>,
        pool: DatabasePool,
    ) -> Self {
        Self {
            host,
            holding_slug,
            holding: holding_id,
            company,
            authorizer,
            approved_fields: None,
            pool,
        }
    }

    pub fn with_approved_fields(mut self, fields: BTreeSet<String>) -> Self {
        self.approved_fields = Some(fields);
        self
    }

    pub fn into_target(self) -> Result<WorkspaceSubmissionHttpTarget, BusinessError> {
        if self.host.is_empty() || self.holding_slug.is_empty() {
            return Err(configuration());
        }
        let service = WorkspaceSubmissionHttpService::new(
            self.authorizer,
            self.holding,
            self.company,
            self.pool,
        );
        let service = match self.approved_fields {
            Some(fields) => service.with_approved_fields(fields),
            None => service,
        };
        Ok(WorkspaceSubmissionHttpTarget {
            host: self.host,
            holding_slug: self.holding_slug,
            service: Arc::new(service),
        })
    }
}

struct SubmissionState {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: BTreeMap<(String, String, String), Arc<WorkspaceSubmissionHttpService>>,
}

pub fn workspace_submission_http_router(
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<WorkspaceSubmissionHttpTarget>,
) -> Result<Router, BusinessError> {
    policy.validate()?;
    let mut configured = BTreeMap::new();
    for target in targets {
        let key = (
            target.host.clone(),
            target.holding_slug.clone(),
            target.service.company_id().as_str().to_owned(),
        );
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || target.service.pool.is_none()
            || configured.insert(key, target.service).is_some()
        {
            return Err(configuration());
        }
    }
    if configured.is_empty() {
        return Err(configuration());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding}/workspaces/{workspace}/forms/{form}/submissions",
            post(submit_form),
        )
        .with_state(Arc::new(SubmissionState {
            policy,
            scopes,
            targets: configured,
        })))
}

async fn submit_form(
    State(state): State<Arc<SubmissionState>>,
    Path((slug, workspace_id, form_id)): Path<(String, String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let result = async {
        let dto = parse_body(&body)?;
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let target = selected_company_target(&state.targets, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        let key = idempotency_key(&headers)?;
        let version = receipt_version(&headers)?;
        let context_user = supplied_context_user(&headers)?;
        let (branch, department) = state.scopes.slugs(&headers)?.clone();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let service = target.clone();
        service
            .submit(
                host,
                inbound.into_proof(),
                move || captured.resolve(),
                workspace_id,
                form_id,
                dto,
                key,
                context_user,
                version,
            )
            .await
    }
    .await;
    respond(result)
}

fn respond(result: Result<WorkspaceSubmissionReceiptDto, Error>) -> Response {
    let result = result.map_err(resolve_outcome);
    let mut response = match result {
        Ok(data) => {
            let mut response = Json(serde_json::json!({ "data": data })).into_response();
            *response.status_mut() = StatusCode::CREATED;
            response
        }
        Err(error) => {
            let error = match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            };
            let status = match error.kind {
                FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
                FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
                FailureKind::Forbidden => StatusCode::FORBIDDEN,
                FailureKind::NotFound => StatusCode::NOT_FOUND,
                FailureKind::Conflict => StatusCode::CONFLICT,
                FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            };
            let body = Json(serde_json::json!({
                "error": {"code": error.code, "message": error.message}
            }))
            .into_response();
            let mut response = Response::new(body.into_body());
            *response.status_mut() = status;
            response
        }
    };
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderName;
    use std::collections::BTreeSet;

    fn dto_json(extra: &str) -> String {
        format!(
            r#"{{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{{"note":"ok"}}{extra}}}"#
        )
    }

    #[test]
    fn valid_dto_parses_exact_versions_and_values() {
        let dto: WorkspaceSubmissionRequestDto = serde_json::from_str(&dto_json("")).unwrap();
        assert_eq!(dto.expected_menu_version, 3);
        assert_eq!(dto.expected_document_version, 7);
        assert_eq!(dto.values["note"], "ok");
        assert!(bounded_versions(dto.expected_menu_version, dto.expected_document_version).is_ok());
    }

    #[test]
    fn parse_body_accepts_canonical_submission() {
        let dto = parse_body(dto_json("").as_bytes()).unwrap();
        assert_eq!(dto.expected_menu_version, 3);
        assert_eq!(dto.expected_document_version, 7);
        assert_eq!(dto.values["note"], "ok");
    }

    #[test]
    fn parse_body_rejects_duplicate_keys_before_decode() {
        for body in [
            r#"{"expectedMenuVersion":3,"expectedMenuVersion":4,"expectedDocumentVersion":7,"values":{"note":"ok"}}"#,
            r#"{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{"note":"ok","note":"forged"}}"#,
            r#"{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{"note":{"a":1,"a":2}}}"#,
            r#"{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{"note":[{"a":1,"a":2}]}}"#,
            r#"{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{"note":"ok","note":1}}"#,
            r#"{"expectedMenuVersion":3,"expectedVersio\u006e":4,"expectedDocumentVersion":7,"values":{"note":"ok"}}"#,
            r#"{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{"note":"ok","no\u0074e":"forged"}}"#,
            r#"{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{"😀":1,"\ud83d\ude00":2}}"#,
            r#"{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{"note":"ok"},"values":{"note":"forged"}}"#,
        ] {
            let error = parse_body(body.as_bytes()).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_SUBMISSION_HTTP_INVALID", "{body}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{body}");
        }
    }

    #[test]
    fn parse_body_does_not_flag_string_contents_or_sibling_keys() {
        for body in [
            r#"{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{"note":"{\"a\":1,\"a\":2}"}}"#,
            r#"{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{"Note":"a","note":"b"}}"#,
            r#"{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{"a":{"note":"x"},"b":{"note":"y"}}}"#,
            r#"{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{"note":"a } \" , { \"note\" : 1"}}"#,
        ] {
            assert!(parse_body(body.as_bytes()).is_ok(), "{body}");
        }
    }

    #[test]
    fn dto_rejects_body_authority_and_unknown_fields() {
        for claim in [
            r#","userId":"u1""#,
            r#","holdingId":"h1""#,
            r#","companyId":"c1""#,
            r#","actorId":"u1""#,
            r#","workspaceId":"w1""#,
            r#","formId":"f1""#,
            r#","sessionId":"s1""#,
            r#","permission":"workspace.query.read""#,
            r#","idempotencyKey":"submission-key-001""#,
            r#","user_id":"u1""#,
            r#","actor_id":"u1""#,
            r#","holding_id":"h1""#,
            r#","company_id":"c1""#,
            r#","workspace_id":"w1""#,
            r#","form_id":"f1""#,
            r#","session_id":"s1""#,
            r#","branchId":"b1""#,
            r#","departmentId":"d1""#,
            r#","branch_id":"b1""#,
            r#","department_id":"d1""#,
        ] {
            assert!(
                serde_json::from_str::<WorkspaceSubmissionRequestDto>(&dto_json(claim)).is_err(),
                "claim must be rejected: {claim}"
            );
        }
    }

    #[test]
    fn dto_rejects_fractional_missing_and_unbounded_versions() {
        assert!(serde_json::from_str::<WorkspaceSubmissionRequestDto>(
            &dto_json("").replace("\"expectedMenuVersion\":3", "\"expectedMenuVersion\":1.5")
        )
        .is_err());
        assert!(serde_json::from_str::<WorkspaceSubmissionRequestDto>(
            r#"{"expectedDocumentVersion":7,"values":{}}"#
        )
        .is_err());
        for (menu, document) in [(0, 1), (1, 0), (MAX_SAFE + 1, 1), (1, MAX_SAFE + 1), (-1, 1)] {
            let error = bounded_versions(menu, document).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_SUBMISSION_HTTP_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        assert!(bounded_versions(1, MAX_SAFE).is_ok());
    }

    #[test]
    fn bounded_values_accepts_bounded_payloads() {
        assert!(bounded_values(&serde_json::json!({ "note": "ok" })).is_ok());
        assert!(bounded_values(&serde_json::json!({ "a": { "b": 1 } })).is_ok());
        assert!(bounded_values(&serde_json::json!({ "a": "x".repeat(8192) })).is_ok());
        let mut within = serde_json::json!("ok");
        for _ in 0..31 {
            within = serde_json::json!([within]);
        }
        assert!(bounded_values(&serde_json::json!({ "a": within })).is_ok());
    }

    #[test]
    fn bounded_values_rejects_unbounded_payloads_before_write() {
        for values in [
            serde_json::json!(["note"]),
            serde_json::json!("note"),
            serde_json::json!(null),
        ] {
            let error = bounded_values(&values).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_SUBMISSION_HTTP_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        let mut wide = serde_json::Map::new();
        for index in 0..257 {
            wide.insert(format!("k{index}"), serde_json::json!(0));
        }
        let long_key = "k".repeat(181);
        let mut deep = serde_json::json!("ok");
        for _ in 0..32 {
            deep = serde_json::json!([deep]);
        }
        for values in [
            Value::Object(wide),
            serde_json::json!({ long_key.clone(): 1 }),
            serde_json::json!({ "": 1 }),
            serde_json::json!({ "a\nb": 1 }),
            serde_json::json!({ "a": { long_key: 1 } }),
            serde_json::json!({ "a": deep }),
            serde_json::json!({ "a": Value::Array(vec![Value::from(0); 257]) }),
            serde_json::json!({ "a": "x".repeat(8193) }),
            serde_json::json!({ "a": vec!["x".repeat(8192); 200] }),
        ] {
            let error = bounded_values(&values).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_SUBMISSION_HTTP_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }

    #[test]
    fn submit_access_requires_exact_submission_permission_only() {
        let access = submit_access();
        assert!(access.api);
        assert_eq!(access.module, None);
        assert_eq!(access.destination, SUBMIT_DESTINATION);
        assert_ne!(SUBMIT_PERMISSION, "workspace.query.read");
        assert_ne!(SUBMIT_DESTINATION, "workspace/query");
        match &access.permission {
            WorkPermissionRequirement::Exact(permission) => {
                assert_eq!(permission.as_str(), SUBMIT_PERMISSION);
                assert!(access
                    .permission
                    .is_satisfied_by(&BTreeSet::from([SUBMIT_PERMISSION.to_string()])));
                assert!(!access
                    .permission
                    .is_satisfied_by(&BTreeSet::from(["workspace.query.read".to_string()])));
                assert!(!access.permission.is_satisfied_by(&BTreeSet::new()));
            }
            _ => panic!("workspace submission access must require the exact submit permission"),
        }
    }

    fn workspace(company: &str, mutation: bool) -> HoldingWorkspaceRequest {
        HoldingWorkspaceRequest {
            company_id: CompanyId::new(company).unwrap(),
            branch_slug: Some("main".into()),
            department_slug: None,
            expected: None,
            mutation,
        }
    }

    #[test]
    fn validated_workspace_pins_company_and_forces_mutation() {
        let expected = CompanyId::new("c1").unwrap();
        let selected = validated_workspace(workspace("c1", false), &expected).unwrap();
        assert!(selected.mutation);
        assert_eq!(selected.company_id, expected);
        assert_eq!(selected.branch_slug.as_deref(), Some("main"));
        let error = validated_workspace(workspace("c2", true), &expected).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "WORKSPACE_SUBMISSION_SCOPE_REQUIRED");
    }

    #[test]
    fn approved_scope_passes_only_the_trusted_service_set() {
        let company = CompanyId::new("c1").unwrap();
        assert_eq!(approved_scope(&company, &None), None);
        let (scope_company, scope_fields) =
            approved_scope(&company, &Some(BTreeSet::new())).unwrap();
        assert_eq!(scope_company, "c1");
        assert!(scope_fields.is_empty());
        let trusted: BTreeSet<String> = BTreeSet::from(["shift.note".to_owned()]);
        let (scope_company, scope_fields) =
            approved_scope(&company, &Some(trusted.clone())).unwrap();
        assert_eq!(scope_company, company.as_str());
        assert_eq!(scope_fields, trusted);
        assert!(!scope_fields.contains("shift.hours"));
    }

    #[test]
    fn placement_requires_complete_pair_or_none() {
        assert!(placement(None, None).is_ok());
        assert!(placement(Some("b1".into()), Some("d1".into())).is_ok());
        for (branch, department) in [
            (Some("b1".to_owned()), None),
            (None, Some("d1".to_owned())),
            (Some("".to_owned()), Some("d1".to_owned())),
            (Some("b".repeat(181)), Some("d1".to_owned())),
            (Some("b\n1".to_owned()), Some("d1".to_owned())),
        ] {
            let error = placement(branch, department).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_SUBMISSION_HTTP_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }

    #[test]
    fn bounded_ids_reject_blank_long_and_control_values() {
        assert!(bounded_id("workspace-1"));
        assert!(bounded_id(&"w".repeat(180)));
        for value in ["", "   ", &"w".repeat(181), "work\nspace"] {
            assert!(!bounded_id(value), "{value:?}");
        }
    }

    #[test]
    fn submit_key_preserves_exact_retry_identity() {
        assert_eq!(submit_key("submission-key-001").unwrap(), "submission-key-001");
        assert_eq!(submit_key("Retry-Key_01").unwrap(), "Retry-Key_01");
        assert_ne!(
            submit_key("Retry-Key_01").unwrap(),
            submit_key("retry-key_01").unwrap()
        );
        for key in ["", "short", "has space-key", " submission-key-001", "key-with-\u{fc}-123"] {
            let error = submit_key(key).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_SUBMISSION_HTTP_INVALID", "{key:?}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{key:?}");
        }
    }

    #[test]
    fn idempotency_key_requires_exactly_one_header() {
        let name = HeaderName::from_static("idempotency-key");
        let mut headers = HeaderMap::new();
        assert_eq!(
            idempotency_key(&headers).unwrap_err().code,
            "WORKSPACE_SUBMISSION_HTTP_INVALID"
        );
        headers.insert(name.clone(), HeaderValue::from_static("submission-key-001"));
        assert_eq!(idempotency_key(&headers).unwrap(), "submission-key-001");
        headers.append(name, HeaderValue::from_static("submission-key-002"));
        assert!(idempotency_key(&headers).is_err());
    }

    fn lazy_pool() -> DatabasePool {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:5432/postgres")
                .unwrap(),
            PoolLimits::default(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn missing_pool_is_explicit_denial() {
        let error = match require_pool(&None) {
            Ok(_) => panic!("missing pool must be denied"),
            Err(error) => error,
        };
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "WORKSPACE_SUBMISSION_POOL_UNAVAILABLE");
        let pool = lazy_pool();
        assert!(require_pool(&Some(pool)).is_ok());
    }

    #[test]
    fn receipt_is_minimal_and_company_pinned() {
        let validated = ValidatedMenuSubmission {
            menu_id: "menu-1".into(),
            company_id: "c1".into(),
            version: 4,
            collection: "ext_records".into(),
            values: BTreeMap::from([(
                "note".into(),
                erpx_agent_server::public::workspace_form::MenuSubmissionValue::Text("ok".into()),
            )]),
            extension_values: BTreeMap::new(),
        };
        let company = CompanyId::new("c1").unwrap();
        let dto = receipt(&validated, &company, "workspace-1", "form-1", None).unwrap();
        let json = serde_json::to_value(&dto).unwrap();
        assert_eq!(json["menuId"], "menu-1");
        assert_eq!(json["companyId"], "c1");
        assert_eq!(json["version"], 4);
        assert_eq!(json["collection"], "ext_records");
        assert_eq!(json["workspaceId"], "workspace-1");
        assert_eq!(json["formId"], "form-1");
        assert_ne!(json["workspaceId"], json["menuId"]);
        assert_ne!(json["formId"], json["menuId"]);
        let keys: BTreeSet<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            BTreeSet::from([
                "collection",
                "companyId",
                "formId",
                "menuId",
                "version",
                "workspaceId",
            ])
        );
        assert!(json.get("values").is_none());
        assert!(json.get("extensionValues").is_none());
        let foreign = CompanyId::new("c2").unwrap();
        let error = receipt(&validated, &foreign, "workspace-1", "form-1", None).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_SUBMISSION_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        for (workspace_id, form_id) in [("", "form-1"), ("workspace-1", " "), ("w\n1", "form-1")] {
            let error = receipt(&validated, &company, workspace_id, form_id, None).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_SUBMISSION_HTTP_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }

    #[tokio::test]
    async fn success_response_wraps_exact_receipt_data_only() {
        let dto = WorkspaceSubmissionReceiptDto {
            menu_id: "menu-1".into(),
            company_id: "c1".into(),
            version: 4,
            collection: "ext_records".into(),
            workspace_id: "workspace-1".into(),
            form_id: "form-1".into(),
            actor_id: None,
        };
        let response = respond(Ok(dto));
        assert_eq!(response.status(), StatusCode::CREATED);
        let bytes = axum::body::to_bytes(response.into_body(), 8192).await.unwrap();
        let root: Value = serde_json::from_slice(&bytes).unwrap();
        let root_keys: BTreeSet<&str> = root
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(root_keys, BTreeSet::from(["data"]));
        let data = &root["data"];
        let data_keys: BTreeSet<&str> = data
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            data_keys,
            BTreeSet::from([
                "collection",
                "companyId",
                "formId",
                "menuId",
                "version",
                "workspaceId",
            ])
        );
        assert_eq!(data["menuId"], "menu-1");
        assert_eq!(data["workspaceId"], "workspace-1");
        assert_eq!(data["formId"], "form-1");
        assert!(data.get("values").is_none());
        assert!(data.get("extensionValues").is_none());
    }

    #[test]
    fn context_user_absent_or_exact_match_is_accepted() {
        assert!(verify_context_user(None, "user-1").is_ok());
        assert!(verify_context_user(Some("user-1"), "user-1").is_ok());
        let name = HeaderName::from_static("x-erpx-context-user");
        let mut headers = HeaderMap::new();
        assert_eq!(supplied_context_user(&headers).unwrap(), None);
        headers.insert(name, HeaderValue::from_static("user-1"));
        let supplied = supplied_context_user(&headers).unwrap();
        assert_eq!(supplied.as_deref(), Some("user-1"));
        assert!(verify_context_user(supplied.as_deref(), "user-1").is_ok());
    }

    #[test]
    fn context_user_mismatch_unbounded_or_duplicate_is_forbidden() {
        for supplied in ["user-2", "", "   ", "user\n1"] {
            let error = verify_context_user(Some(supplied), "user-1").unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden, "{supplied:?}");
            assert_eq!(error.code, "WORKSPACE_SUBMISSION_ACTOR_FORBIDDEN", "{supplied:?}");
        }
        let long = "u".repeat(181);
        let error = verify_context_user(Some(&long), &long).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "WORKSPACE_SUBMISSION_ACTOR_FORBIDDEN");
        let name = HeaderName::from_static("x-erpx-context-user");
        let mut headers = HeaderMap::new();
        headers.insert(name.clone(), HeaderValue::from_static("user-1"));
        headers.append(name, HeaderValue::from_static("user-1"));
        let error = supplied_context_user(&headers).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "WORKSPACE_SUBMISSION_ACTOR_FORBIDDEN");
    }

    #[test]
    fn receipt_version_defaults_to_v1_and_v2_is_explicit() {
        let name = HeaderName::from_static("x-erpx-receipt-version");
        assert_eq!(receipt_version(&HeaderMap::new()).unwrap(), ReceiptVersion::V1);
        for (value, expected) in [("1", ReceiptVersion::V1), ("2", ReceiptVersion::V2)] {
            let mut headers = HeaderMap::new();
            headers.insert(name.clone(), HeaderValue::from_static(value));
            assert_eq!(receipt_version(&headers).unwrap(), expected, "{value:?}");
        }
    }

    #[test]
    fn receipt_version_rejects_malformed_and_duplicate_values() {
        let name = HeaderName::from_static("x-erpx-receipt-version");
        for value in ["", "0", "3", "v2", "02", "two"] {
            let mut headers = HeaderMap::new();
            headers.insert(name.clone(), HeaderValue::from_static(value));
            let error = receipt_version(&headers).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_SUBMISSION_HTTP_INVALID", "{value:?}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{value:?}");
        }
        let mut headers = HeaderMap::new();
        headers.insert(name.clone(), HeaderValue::from_static("2"));
        headers.append(name, HeaderValue::from_static("2"));
        assert!(receipt_version(&headers).is_err());
    }

    #[test]
    fn receipt_v1_omits_actor_and_v2_emits_only_proof_actor() {
        let validated = ValidatedMenuSubmission {
            menu_id: "menu-1".into(),
            company_id: "c1".into(),
            version: 4,
            collection: "ext_records".into(),
            values: BTreeMap::new(),
            extension_values: BTreeMap::new(),
        };
        let company = CompanyId::new("c1").unwrap();
        let v1 = receipt(&validated, &company, "workspace-1", "form-1", None).unwrap();
        let v1_json = serde_json::to_value(&v1).unwrap();
        assert!(v1_json.get("actorId").is_none());
        assert_eq!(v1_json.as_object().unwrap().len(), 6);
        let v2 = receipt(
            &validated,
            &company,
            "workspace-1",
            "form-1",
            Some("user-1".into()),
        )
        .unwrap();
        let v2_json = serde_json::to_value(&v2).unwrap();
        assert_eq!(v2_json["actorId"], "user-1");
        assert_eq!(v2_json.as_object().unwrap().len(), 7);
    }

    use erpx_agent_server::public::supplementary_menu::MenuFieldKind;
    use erpx_agent_server::public::workspace_form::MenuField;

    struct Fake {
        fields_calls: usize,
        submit_calls: usize,
        submit_keys: Vec<String>,
        permitted: Vec<MenuField>,
        denied: bool,
    }

    impl FormPort for Fake {
        fn fields(
            &mut self,
            _request: &WorkspaceFormRequest,
        ) -> impl std::future::Future<Output = Result<Vec<MenuField>, WorkspaceFormError>> + Send + '_
        {
            self.fields_calls += 1;
            if self.denied {
                return std::future::ready(Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "WORKSPACE_FORM_ACTOR_DENIED",
                    "Denied.",
                )
                .into()));
            }
            std::future::ready(Ok(self.permitted.clone()))
        }

        fn submit(
            &mut self,
            request: &WorkspaceFormSubmitRequest,
        ) -> impl std::future::Future<Output = Result<ValidatedMenuSubmission, WorkspaceFormError>>
        + Send
        + '_
        {
            self.submit_calls += 1;
            self.submit_keys.push(request.idempotency_key.clone());
            std::future::ready(Ok(ValidatedMenuSubmission {
                menu_id: "menu-1".to_owned(),
                company_id: "c1".to_owned(),
                version: 4,
                collection: "ext_records".to_owned(),
                values: BTreeMap::new(),
                extension_values: BTreeMap::new(),
            }))
        }
    }

    fn field(name: &str) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: format!("shift.{name}"),
        }
    }

    fn gated_request(submission: Value) -> WorkspaceFormSubmitRequest {
        WorkspaceFormSubmitRequest {
            form: WorkspaceFormRequest {
                company_id: "c1".to_owned(),
                workspace_id: "workspace-1".to_owned(),
                actor_id: "user-1".to_owned(),
                form_id: Some("form-1".to_owned()),
                expected_menu_version: 3,
                expected_document_version: 7,
                branch_id: None,
                department_id: None,
            },
            submission,
            idempotency_key: "submission-key-001".to_owned(),
        }
    }

    fn denied_code(error: WorkspaceFormError) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => panic!("persistence error"),
        }
    }

    #[tokio::test]
    async fn denied_field_never_reaches_write() {
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            submit_keys: Vec::new(),
            permitted: vec![field("note")],
            denied: false,
        };
        let request = gated_request(serde_json::json!({ "hours": 1 }));
        let error = denied_code(gated_submit(&mut fake, &request).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(fake.fields_calls, 1);
        assert_eq!(fake.submit_calls, 0);
    }

    #[tokio::test]
    async fn forged_principal_field_never_reaches_write() {
        for claim in [
            "actorId",
            "ActorId",
            "userId",
            "holdingId",
            "companyId",
            "sessionId",
            "core.actor",
        ] {
            let mut fake = Fake {
                fields_calls: 0,
                submit_calls: 0,
                submit_keys: Vec::new(),
                permitted: vec![field("note")],
                denied: false,
            };
            let mut submission = serde_json::Map::new();
            submission.insert(claim.to_owned(), serde_json::json!("victim"));
            submission.insert("note".to_owned(), serde_json::json!("hi"));
            let request = gated_request(Value::Object(submission));
            let error = denied_code(gated_submit(&mut fake, &request).await.unwrap_err());
            assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED", "{claim}");
            assert_eq!(error.kind, FailureKind::Forbidden, "{claim}");
            assert_eq!(fake.fields_calls, 1, "{claim}");
            assert_eq!(fake.submit_calls, 0, "{claim}");
        }
    }

    #[tokio::test]
    async fn nested_unauthorized_field_never_reaches_write() {
        for submission in [
            serde_json::json!({ "note": { "secret": "forged-secret-value" } }),
            serde_json::json!({ "note": [{ "extra": "forged" }] }),
            serde_json::json!({ "note": { "core_note": "forged" } }),
            serde_json::json!({ "note": { "actorId": "victim" } }),
            serde_json::json!({ "note": { "deep": { "deeper": { "unknown_field": 1 } } } }),
            serde_json::json!({ "note": [[[{ "core_hours": 1 }]]] }),
        ] {
            let mut fake = Fake {
                fields_calls: 0,
                submit_calls: 0,
                submit_keys: Vec::new(),
                permitted: vec![field("note"), field("hours")],
                denied: false,
            };
            let request = gated_request(submission);
            let error = denied_code(gated_submit(&mut fake, &request).await.unwrap_err());
            assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(
                error.message,
                "The submission includes a field that is not a permitted workspace form field for this record."
            );
            for denied in ["secret", "forged", "core", "actorId", "victim", "unknown_field"] {
                assert!(!error.message.contains(denied), "{denied}");
                assert!(!error.code.contains(denied), "{denied}");
            }
            assert_eq!(fake.fields_calls, 1);
            assert_eq!(fake.submit_calls, 0);
        }
    }

    #[tokio::test]
    async fn revoked_rights_never_reach_write() {
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            submit_keys: Vec::new(),
            permitted: Vec::new(),
            denied: true,
        };
        let request = gated_request(serde_json::json!({ "note": "hi" }));
        let error = denied_code(gated_submit(&mut fake, &request).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_ACTOR_DENIED");
        assert_eq!(fake.fields_calls, 1);
        assert_eq!(fake.submit_calls, 0);
    }

    #[tokio::test]
    async fn permitted_field_reaches_submit_once() {
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            submit_keys: Vec::new(),
            permitted: vec![field("note")],
            denied: false,
        };
        let request = gated_request(serde_json::json!({ "note": "hi" }));
        let validated = gated_submit(&mut fake, &request).await.unwrap();
        assert_eq!(fake.fields_calls, 1);
        assert_eq!(fake.submit_calls, 1);
        let company = CompanyId::new("c1").unwrap();
        let dto = receipt(
            &validated,
            &company,
            "workspace-1",
            "form-1",
            Some("user-1".into()),
        )
        .unwrap();
        assert_eq!(dto.actor_id.as_deref(), Some("user-1"));
        assert_eq!(dto.workspace_id, "workspace-1");
        assert_eq!(dto.form_id, "form-1");
    }

    #[test]
    fn parse_body_preserves_explicit_null_clear_distinct_from_omission() {
        let cleared = parse_body(
            r#"{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{"note":"done","qty":null}}"#
                .as_bytes(),
        )
        .unwrap();
        assert!(cleared.values.as_object().unwrap().contains_key("qty"));
        assert!(cleared.values["qty"].is_null());
        assert!(bounded_values(&cleared.values).is_ok());
        let omitted = parse_body(
            r#"{"expectedMenuVersion":3,"expectedDocumentVersion":7,"values":{"note":"done"}}"#
                .as_bytes(),
        )
        .unwrap();
        assert!(!omitted.values.as_object().unwrap().contains_key("qty"));
        assert!(bounded_values(&omitted.values).is_ok());
        assert_ne!(cleared.values, omitted.values);
    }

    struct Cap {
        permitted: Vec<MenuField>,
        sent: Vec<Value>,
    }

    impl FormPort for Cap {
        fn fields(
            &mut self,
            _request: &WorkspaceFormRequest,
        ) -> impl std::future::Future<Output = Result<Vec<MenuField>, WorkspaceFormError>> + Send + '_
        {
            std::future::ready(Ok(self.permitted.clone()))
        }

        fn submit(
            &mut self,
            request: &WorkspaceFormSubmitRequest,
        ) -> impl std::future::Future<Output = Result<ValidatedMenuSubmission, WorkspaceFormError>>
        + Send
        + '_
        {
            self.sent.push(request.submission.clone());
            std::future::ready(Ok(ValidatedMenuSubmission {
                menu_id: "menu-1".to_owned(),
                company_id: "c1".to_owned(),
                version: 4,
                collection: "ext_records".to_owned(),
                values: BTreeMap::new(),
                extension_values: BTreeMap::new(),
            }))
        }
    }

    #[tokio::test]
    async fn explicit_optional_clear_reaches_submit_distinct_from_omission() {
        let mut cap = Cap {
            permitted: vec![field("note"), field("qty")],
            sent: Vec::new(),
        };
        let cleared = gated_request(serde_json::json!({ "note": "done", "qty": null }));
        gated_submit(&mut cap, &cleared).await.unwrap();
        let omitted = gated_request(serde_json::json!({ "note": "done" }));
        gated_submit(&mut cap, &omitted).await.unwrap();
        assert_eq!(cap.sent.len(), 2);
        assert!(cap.sent[0]["qty"].is_null());
        assert!(!cap.sent[1].as_object().unwrap().contains_key("qty"));
        assert_ne!(cap.sent[0], cap.sent[1]);
    }

    #[tokio::test]
    async fn unauthorized_null_clear_never_reaches_submit() {
        let mut cap = Cap {
            permitted: vec![field("note")],
            sent: Vec::new(),
        };
        let request = gated_request(serde_json::json!({ "salary": null }));
        let error = denied_code(gated_submit(&mut cap, &request).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(cap.sent.is_empty());
    }

    #[tokio::test]
    async fn retry_reuses_exact_idempotency_key_and_denied_retry_never_reaches_submit() {
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            submit_keys: Vec::new(),
            permitted: vec![field("note")],
            denied: false,
        };
        let request = gated_request(serde_json::json!({ "note": "hi" }));
        gated_submit(&mut fake, &request).await.unwrap();
        gated_submit(&mut fake, &request).await.unwrap();
        assert_eq!(
            fake.submit_keys,
            vec![
                "submission-key-001".to_owned(),
                "submission-key-001".to_owned()
            ]
        );
        for denied_retry in [
            serde_json::json!({ "salary": 1 }),
            serde_json::json!({ "note": { "note": "forged" } }),
            serde_json::json!({ "note": [{ "salary": 1 }] }),
        ] {
            let request = gated_request(denied_retry);
            let error = denied_code(gated_submit(&mut fake, &request).await.unwrap_err());
            assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(fake.submit_calls, 2);
        }
        assert_eq!(fake.fields_calls, 5);
    }

    struct ReplayFake {
        fields_calls: usize,
        submit_calls: usize,
        permitted: Vec<MenuField>,
        current: Vec<MenuField>,
        response: ValidatedMenuSubmission,
    }

    impl FormPort for ReplayFake {
        fn fields(
            &mut self,
            _request: &WorkspaceFormRequest,
        ) -> impl std::future::Future<Output = Result<Vec<MenuField>, WorkspaceFormError>> + Send + '_
        {
            self.fields_calls += 1;
            std::future::ready(Ok(
                if self.fields_calls == 1 {
                    self.permitted.clone()
                } else {
                    self.current.clone()
                },
            ))
        }

        fn submit(
            &mut self,
            _request: &WorkspaceFormSubmitRequest,
        ) -> impl std::future::Future<Output = Result<ValidatedMenuSubmission, WorkspaceFormError>>
        + Send
        + '_ {
            self.submit_calls += 1;
            std::future::ready(Ok(self.response.clone()))
        }
    }

    fn replay_response(hidden: bool) -> ValidatedMenuSubmission {
        use erpx_agent_server::public::workspace_form::MenuSubmissionValue;
        let mut values = BTreeMap::from([(
            "note".to_owned(),
            MenuSubmissionValue::Text("hi".to_owned()),
        )]);
        let mut extension_values = BTreeMap::from([(
            "shift.note".to_owned(),
            MenuSubmissionValue::Text("hi".to_owned()),
        )]);
        if hidden {
            values.insert(
                "salary".to_owned(),
                MenuSubmissionValue::Text("9".to_owned()),
            );
            extension_values.insert(
                "shift.salary".to_owned(),
                MenuSubmissionValue::Text("9".to_owned()),
            );
        }
        ValidatedMenuSubmission {
            menu_id: "menu-1".to_owned(),
            company_id: "c1".to_owned(),
            version: 4,
            collection: "ext_records".to_owned(),
            values,
            extension_values,
        }
    }

    #[tokio::test]
    async fn replay_response_with_now_hidden_field_is_denied() {
        let mut fake = ReplayFake {
            fields_calls: 0,
            submit_calls: 0,
            permitted: vec![field("note")],
            current: vec![field("note")],
            response: replay_response(true),
        };
        let request = gated_request(serde_json::json!({ "note": "hi" }));
        let error = denied_code(gated_submit(&mut fake, &request).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(fake.submit_calls, 1);
        assert_eq!(fake.fields_calls, 1);
    }

    #[tokio::test]
    async fn replay_response_with_now_hidden_extension_is_denied() {
        let mut response = replay_response(false);
        use erpx_agent_server::public::workspace_form::MenuSubmissionValue;
        response.extension_values.insert(
            "shift.salary".to_owned(),
            MenuSubmissionValue::Text("9".to_owned()),
        );
        let mut fake = ReplayFake {
            fields_calls: 0,
            submit_calls: 0,
            permitted: vec![field("note")],
            current: vec![field("note")],
            response,
        };
        let request = gated_request(serde_json::json!({ "note": "hi" }));
        let error = denied_code(gated_submit(&mut fake, &request).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(fake.submit_calls, 1);
        assert_eq!(fake.fields_calls, 1);
    }

    #[tokio::test]
    async fn replay_response_within_current_grant_is_returned() {
        let mut fake = ReplayFake {
            fields_calls: 0,
            submit_calls: 0,
            permitted: vec![field("note")],
            current: vec![field("note")],
            response: replay_response(false),
        };
        let request = gated_request(serde_json::json!({ "note": "hi" }));
        let submitted = gated_submit(&mut fake, &request).await.unwrap();
        assert_eq!(submitted, replay_response(false));
        assert_eq!(fake.submit_calls, 1);
        assert_eq!(fake.fields_calls, 1);
    }

    #[tokio::test]
    async fn admitted_grant_governs_response_when_grant_narrows() {
        let mut fake = ReplayFake {
            fields_calls: 0,
            submit_calls: 0,
            permitted: vec![field("note"), field("salary")],
            current: vec![field("note")],
            response: replay_response(true),
        };
        let request = gated_request(serde_json::json!({ "note": "hi", "salary": "9" }));
        let submitted = gated_submit(&mut fake, &request).await.unwrap();
        assert_eq!(submitted, replay_response(true));
        assert_eq!(fake.submit_calls, 1);
        assert_eq!(fake.fields_calls, 1);
    }

    #[test]
    fn submission_error_types_ambiguous_commit_as_unknown_and_other_persistence_as_unavailable() {
        use erpx_platform_runtime_server::public::postgres::PersistenceError;
        let ambiguous = submission_error(PgTransactionError::Persistence(PersistenceError::new(
            "TRANSACTION_COMMIT_AMBIGUOUS",
        )));
        let PgTransactionError::Business(error) = ambiguous else {
            panic!("ambiguous commit must resolve to a business error");
        };
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "WORKSPACE_SUBMISSION_OUTCOME_UNKNOWN");
        assert!(!error.message.contains("TRANSACTION_COMMIT_AMBIGUOUS"));
        let other = submission_error(PgTransactionError::Persistence(PersistenceError::new(
            "POSTGRES_OPERATION_FAILED",
        )));
        let PgTransactionError::Business(error) = other else {
            panic!("other persistence must resolve to a business error");
        };
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "WORKSPACE_SUBMISSION_UNAVAILABLE");
        assert!(!error.message.contains("POSTGRES_OPERATION_FAILED"));
        let business = submission_error(PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            "Denied.",
        )));
        let PgTransactionError::Business(error) = business else {
            panic!("business error must pass through");
        };
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
    }

    #[tokio::test]
    async fn ambiguous_commit_response_is_typed_unknown_without_sensitive_data() {
        use erpx_platform_runtime_server::public::postgres::PersistenceError;
        let response = respond(Err(PgTransactionError::Persistence(PersistenceError::new(
            "TRANSACTION_COMMIT_AMBIGUOUS",
        ))));
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = axum::body::to_bytes(response.into_body(), 8192).await.unwrap();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(!text.contains("TRANSACTION_COMMIT_AMBIGUOUS"), "{text}");
        let root: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(root["error"]["code"], "WORKSPACE_SUBMISSION_OUTCOME_UNKNOWN");
        assert_eq!(
            root["error"]["message"],
            "The workspace form submission outcome is unknown. Retry with the same Idempotency-Key to resolve it."
        );
        assert!(root.get("data").is_none());
    }

    #[tokio::test]
    async fn other_persistence_response_is_typed_unavailable_without_sensitive_data() {
        use erpx_platform_runtime_server::public::postgres::PersistenceError;
        let response = respond(Err(PgTransactionError::Persistence(PersistenceError::new(
            "POSTGRES_OPERATION_FAILED",
        ))));
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = axum::body::to_bytes(response.into_body(), 8192).await.unwrap();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(!text.contains("POSTGRES_OPERATION_FAILED"), "{text}");
        let root: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(root["error"]["code"], "WORKSPACE_SUBMISSION_UNAVAILABLE");
        assert!(root.get("data").is_none());
    }
}


