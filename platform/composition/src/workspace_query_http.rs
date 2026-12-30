use crate::workspace_query::{
    Actor, ActorAuthorityPort, Agg, AggKind, Answer, Broker, Cell, Decision, DiscoveredBinding,
    FieldAuth, FieldFacts, Filter, Fut, MenuAuth, MenuFacts, Op, OwnerQuery,
    PublishedBindingPort, Query, RecordAuth, RecordFacts, Row, Sort, Target, TrustedActor, Val,
    WorkspaceBindingKey, WorkspaceQueryAuthorizer,
    authority::{PgActorAuthorityPort, QUERY_DESTINATION, QUERY_READ},
};
use erpx_agent_server::public::supplementary_menu::MenuFieldKind;
use crate::http_scope::BusinessScopeSlugs;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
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
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind, HoldingId};
use sqlx::PgConnection;
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    sync::{Arc, Mutex},
};

type Error = PgTransactionError<BusinessError>;

fn query_access(module: String) -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: WorkPermissionRequirement::Exact(QUERY_READ.into()),
        module: Some(module),
        destination: QUERY_DESTINATION.into(),
        api: true,
    }
}

fn require_query_read(current: &AuthorizedWorkContext) -> Result<RequestIdentity, BusinessError> {
    current.require_permission(QUERY_READ)?;
    Ok(RequestIdentity::from_context(current))
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_QUERY_HTTP_INVALID", message)
}

pub use erpx_contracts::workspace::query::{
    AggDto, AggKindDto, CellDto, DiscoveredFieldDto, FilterDto, MenuFieldKindDto, OpDto, RowDto,
    SortDto, TargetDto, ValDto, WorkspaceBindingDiscoveryRequestDto,
    WorkspaceBindingDiscoveryResponseDto, WorkspaceQueryRequestDto, WorkspaceQueryResponseDto,
};
use erpx_contracts::workspace::query::{
    MAX_DISCOVERY_FIELDS, MAX_FIELD_LEN, MAX_GROUPS, MAX_ID_LEN, MAX_LABEL_LEN, MAX_TARGET_LEN,
    MAX_TEXT_LEN, MIN_CELL,
};

impl From<ValDto> for Val {
    fn from(value: ValDto) -> Self {
        match value {
            ValDto::Null => Val::Null,
            ValDto::Bool(v) => Val::Bool(v),
            ValDto::Int(v) => Val::Int(v),
            ValDto::Text(v) => Val::Text(v),
        }
    }
}

impl From<&Val> for ValDto {
    fn from(value: &Val) -> Self {
        match value {
            Val::Null => ValDto::Null,
            Val::Bool(v) => ValDto::Bool(*v),
            Val::Int(v) => ValDto::Int(*v),
            Val::Text(v) => ValDto::Text(v.clone()),
        }
    }
}

impl From<OpDto> for Op {
    fn from(value: OpDto) -> Self {
        match value {
            OpDto::Eq => Op::Eq,
            OpDto::Gt => Op::Gt,
            OpDto::Ge => Op::Ge,
            OpDto::Lt => Op::Lt,
            OpDto::Le => Op::Le,
            OpDto::In => Op::In,
        }
    }
}

impl From<AggKindDto> for AggKind {
    fn from(value: AggKindDto) -> Self {
        match value {
            AggKindDto::Count => AggKind::Count,
            AggKindDto::Sum => AggKind::Sum,
            AggKindDto::Min => AggKind::Min,
            AggKindDto::Max => AggKind::Max,
        }
    }
}

impl TryFrom<WorkspaceQueryRequestDto> for Query {
    type Error = BusinessError;

    fn try_from(dto: WorkspaceQueryRequestDto) -> Result<Self, BusinessError> {
        Query::new(
            Target {
                app: dto.target.app,
                module: dto.target.module,
                record_type: dto.target.record_type,
            },
            dto.fields,
            dto.filters
                .into_iter()
                .map(|f| Filter {
                    field: f.field,
                    op: f.op.into(),
                    values: f.values.into_iter().map(Val::from).collect(),
                })
                .collect(),
            dto.sorts
                .into_iter()
                .map(|s| Sort {
                    field: s.field,
                    descending: s.descending,
                })
                .collect(),
            dto.limit,
            dto.offset,
            dto.agg.map(|a| Agg {
                kind: a.kind.into(),
                field: a.field,
                group_by: a.group_by,
            }),
        )
    }
}

fn apply_masks(row: &Row) -> RowDto {
    let values = row
        .values
        .iter()
        .map(|(name, value)| {
            let dto = if row.masked.contains(name) {
                ValDto::Null
            } else {
                ValDto::from(value)
            };
            (name.clone(), dto)
        })
        .collect();
    RowDto {
        values,
        masked: row.masked.iter().cloned().collect(),
    }
}

impl From<Answer> for WorkspaceQueryResponseDto {
    fn from(answer: Answer) -> Self {
        match answer {
            Answer::Rows(rows) => WorkspaceQueryResponseDto::Rows {
                rows: rows.iter().map(apply_masks).collect(),
            },
            Answer::Cells(cells) => WorkspaceQueryResponseDto::Cells {
                cells: cells
                    .items
                    .iter()
                    .map(|cell: &Cell| CellDto {
                        group: cell.group.as_ref().map(ValDto::from),
                        count: cell.count,
                        value: cell.value.as_ref().map(ValDto::from),
                    })
                    .collect(),
                suppressed: cells.suppressed,
            },
        }
    }
}

fn menu_field_kind_dto(kind: MenuFieldKind) -> MenuFieldKindDto {
    match kind {
        MenuFieldKind::Text => MenuFieldKindDto::Text,
        MenuFieldKind::Number => MenuFieldKindDto::Number,
        MenuFieldKind::Money => MenuFieldKindDto::Money,
        MenuFieldKind::Boolean => MenuFieldKindDto::Boolean,
        MenuFieldKind::Date => MenuFieldKindDto::Date,
    }
}

impl From<DiscoveredBinding> for WorkspaceBindingDiscoveryResponseDto {
    fn from(binding: DiscoveredBinding) -> Self {
        Self {
            target: TargetDto {
                app: binding.target.app,
                module: binding.target.module,
                record_type: binding.target.record_type,
            },
            workspace_id: binding.key.workspace_id,
            menu_id: binding.key.menu_id,
            fields: binding
                .fields
                .into_iter()
                .map(|field| DiscoveredFieldDto {
                    name: field.name,
                    label: field.label,
                    kind: menu_field_kind_dto(field.kind),
                    masked: field.masked,
                })
                .collect(),
        }
    }
}

fn owner_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_QUERY_OWNER_UNAVAILABLE",
        "The owning workspace query is unavailable.",
    )
}

fn val_bound(value: &Val) -> bool {
    match value {
        Val::Text(text) => text.chars().count() <= MAX_TEXT_LEN && !text.contains('\0'),
        _ => true,
    }
}

fn cell_val_bound(value: &Val) -> bool {
    match value {
        Val::Int(_) => true,
        Val::Text(_) => val_bound(value),
        _ => false,
    }
}

fn ensure_bound_answer(answer: &Answer, query: &Query) -> Result<(), BusinessError> {
    match (query.agg(), answer) {
        (None, Answer::Rows(rows)) => {
            if rows.len() > query.limit() as usize {
                return Err(owner_unavailable());
            }
            let bound: BTreeSet<&str> = query.fields().iter().map(String::as_str).collect();
            for row in rows {
                let keys: BTreeSet<&str> = row.values.keys().map(String::as_str).collect();
                if keys != bound
                    || !row.masked.iter().all(|name| bound.contains(name.as_str()))
                {
                    return Err(owner_unavailable());
                }
                for (name, value) in &row.values {
                    let bad = if row.masked.contains(name) {
                        *value != Val::Null
                    } else {
                        !val_bound(value)
                    };
                    if bad {
                        return Err(owner_unavailable());
                    }
                }
            }
            Ok(())
        }
        (Some(agg), Answer::Cells(cells)) => {
            if cells.items.len() > (query.limit() as usize).min(MAX_GROUPS) {
                return Err(owner_unavailable());
            }
            let mut seen: BTreeSet<Option<Val>> = BTreeSet::new();
            for cell in &cells.items {
                let group_ok = match (&agg.group_by, &cell.group) {
                    (None, None) => true,
                    (Some(_), Some(value)) => cell_val_bound(value),
                    _ => false,
                };
                let value_ok = match (&agg.field, &agg.kind) {
                    (None, _) => cell.value.is_none(),
                    (Some(_), AggKind::Sum) => matches!(cell.value, Some(Val::Int(_))),
                    (Some(_), _) => cell.value.as_ref().is_some_and(cell_val_bound),
                };
                if !group_ok || !value_ok || cell.count < MIN_CELL || !seen.insert(cell.group.clone()) {
                    return Err(owner_unavailable());
                }
            }
            Ok(())
        }
        _ => Err(owner_unavailable()),
    }
}

#[derive(Clone, Copy)]
pub struct WorkspaceQuerySources;

impl HoldingWorkSourcePreparation for WorkspaceQuerySources {
    fn prepare<'c>(
        &'c self,
        _connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RequestIdentity {
    user_id: String,
    session_id: String,
    holding_id: String,
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    assignment_id: String,
    assignment_version: i64,
    assignment_scope: WorkScopeKind,
    assignment_scope_node_id: Option<String>,
    role: String,
    revision: i64,
    role_revision: i64,
    identity_version: i64,
}

impl RequestIdentity {
    fn from_context(current: &AuthorizedWorkContext) -> Self {
        let workspace = current.selection().workspace();
        Self {
            user_id: current.user_id().as_str().to_owned(),
            session_id: current.session_id().as_str().to_owned(),
            holding_id: current.holding_id().as_str().to_owned(),
            company_id: workspace.company_id.as_str().to_owned(),
            branch_id: workspace
                .branch_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            department_id: workspace
                .department_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            assignment_id: current.selection().assignment().id.as_str().to_owned(),
            assignment_version: current.selection().assignment().version,
            assignment_scope: current.selection().assignment().scope_kind,
            assignment_scope_node_id: current
                .selection()
                .assignment()
                .scope_node_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            role: current.selection().assignment().role.clone(),
            revision: current.selection().revision(),
            role_revision: current.selection().role_revision(),
            identity_version: current.identity_version(),
        }
    }

    fn ensure_same(&self, fresh: &Self) -> Result<(), BusinessError> {
        if self != fresh {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "WORKSPACE_QUERY_AUTHORITY_CHANGED",
                "The trusted work context is no longer current.",
            ));
        }
        Ok(())
    }
}

fn policy_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_POLICY_UNAVAILABLE",
        "Workspace query policy is unavailable for this Company.",
    )
}

fn stale_record() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_RECORD_DENIED",
        "This record scope is not available to your assignment.",
    )
}

fn ensure_current_record(fresh: &RecordFacts, actor_company: &str) -> Result<(), BusinessError> {
    if !fresh.admitted || fresh.company_id != actor_company {
        return Err(stale_record());
    }
    Ok(())
}

fn stale_scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_SCOPE_STALE",
        "This workspace scope changed during the read.",
    )
}

fn ensure_same_scope<T: PartialEq>(before: &T, after: &T) -> Result<(), BusinessError> {
    if before != after {
        return Err(stale_scope());
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Eff {
    Share,
    Masked,
    Menu,
    Field,
}

fn effective(menu: &MenuFacts, field: &FieldFacts, name: &str) -> Eff {
    let Some(entry) = menu.fields.get(name) else {
        return Eff::Menu;
    };
    if !entry.readable {
        return Eff::Menu;
    }
    match field.decisions.get(name) {
        Some(Decision::Share) if !entry.masked => Eff::Share,
        Some(Decision::Share) | Some(Decision::Masked) => Eff::Masked,
        _ => Eff::Field,
    }
}

fn menu_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_MENU_DENIED",
        "This workspace surface is not available in your menu.",
    )
}

fn field_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_FIELD_DENIED",
        "This field is not available for this query.",
    )
}

fn agg_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_AGGREGATE_DENIED",
        "This aggregate would expose restricted field values.",
    )
}

fn denied_for(eff: Eff, agg_mode: bool) -> BusinessError {
    match eff {
        Eff::Menu => menu_denied(),
        _ => {
            if agg_mode {
                agg_denied()
            } else {
                field_denied()
            }
        }
    }
}

fn revalidate_delivery(
    before_menu: &MenuFacts,
    after_menu: &MenuFacts,
    before_field: &FieldFacts,
    after_field: &FieldFacts,
    query: &Query,
) -> Result<BTreeSet<String>, BusinessError> {
    if !after_menu.admitted
        || before_menu.admitted != after_menu.admitted
        || before_menu.holding_id != after_menu.holding_id
        || before_menu.company_id != after_menu.company_id
        || before_menu.version != after_menu.version
        || before_menu.menu_version != after_menu.menu_version
        || before_field.effective_at != after_field.effective_at
    {
        return Err(stale_scope());
    }
    let agg_mode = query.agg().is_some();
    let mut required: BTreeSet<&str> = BTreeSet::new();
    required.extend(query.filters().iter().map(|filter| filter.field.as_str()));
    required.extend(query.sorts().iter().map(|sort| sort.field.as_str()));
    if let Some(agg) = query.agg() {
        if let Some(field_name) = &agg.field {
            required.insert(field_name.as_str());
        }
        if let Some(group_by) = &agg.group_by {
            required.insert(group_by.as_str());
        }
    }
    for name in &required {
        let eff = effective(after_menu, after_field, name);
        if eff != Eff::Share {
            return Err(denied_for(eff, agg_mode));
        }
    }
    let mut remask: BTreeSet<String> = BTreeSet::new();
    if !agg_mode {
        for name in query.fields() {
            match effective(after_menu, after_field, name) {
                Eff::Share => {}
                Eff::Masked => {
                    remask.insert(name.clone());
                }
                eff => return Err(denied_for(eff, false)),
            }
        }
    }
    Ok(remask)
}

fn apply_remask(answer: &mut Answer, remask: &BTreeSet<String>) {
    if remask.is_empty() {
        return;
    }
    let Answer::Rows(rows) = answer else { return };
    for row in rows.iter_mut() {
        for name in remask {
            if let Some(value) = row.values.get_mut(name) {
                *value = Val::Null;
                row.masked.insert(name.clone());
            }
        }
    }
}

#[derive(Default)]
struct CapturedFacts {
    menu: Option<MenuFacts>,
    record: Option<RecordFacts>,
    field: Option<FieldFacts>,
}

struct CapturingAuth<'a> {
    inner: &'a WorkspaceQueryAuthorizer,
    facts: Arc<Mutex<CapturedFacts>>,
}

impl MenuAuth for CapturingAuth<'_> {
    fn menu<'a>(&'a self, actor: &'a Actor, target: &'a Target) -> Fut<'a, MenuFacts> {
        Box::pin(async move {
            let facts = self.inner.menu(actor, target).await?;
            if let Ok(mut captured) = self.facts.lock() {
                captured.menu = Some(facts.clone());
            }
            Ok(facts)
        })
    }
}

impl RecordAuth for CapturingAuth<'_> {
    fn record<'a>(&'a self, actor: &'a Actor, target: &'a Target) -> Fut<'a, RecordFacts> {
        Box::pin(async move {
            let facts = self.inner.record(actor, target).await?;
            if let Ok(mut captured) = self.facts.lock() {
                captured.record = Some(facts.clone());
            }
            Ok(facts)
        })
    }
}

impl FieldAuth for CapturingAuth<'_> {
    fn field<'a>(
        &'a self,
        actor: &'a Actor,
        target: &'a Target,
        now: i64,
    ) -> Fut<'a, FieldFacts> {
        Box::pin(async move {
            let facts = self.inner.field(actor, target, now).await?;
            if let Ok(mut captured) = self.facts.lock() {
                captured.field = Some(facts.clone());
            }
            Ok(facts)
        })
    }
}

fn admitted_facts(
    captured: &Arc<Mutex<CapturedFacts>>,
) -> Result<(MenuFacts, RecordFacts, FieldFacts), Error> {
    let admitted = captured
        .lock()
        .map_err(|_| PgTransactionError::Business(stale_scope()))?;
    Ok((
        admitted
            .menu
            .clone()
            .ok_or_else(|| PgTransactionError::Business(stale_scope()))?,
        admitted
            .record
            .clone()
            .ok_or_else(|| PgTransactionError::Business(stale_scope()))?,
        admitted
            .field
            .clone()
            .ok_or_else(|| PgTransactionError::Business(stale_scope()))?,
    ))
}

fn require_policy(
    policy: &Option<Arc<dyn PublishedBindingPort>>,
) -> Result<Arc<dyn PublishedBindingPort>, BusinessError> {
    policy.clone().ok_or_else(policy_denied)
}

fn authority_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_AUTHORITY_UNAVAILABLE",
        "Workspace query live authority is unavailable for this Company.",
    )
}

fn scope_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

fn company_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_COMPANY_REQUIRED",
        "Select the Company before reading this Holding workspace.",
    )
}

fn pick_target<'a, T>(
    targets: &'a BTreeMap<(String, String, String), T>,
    host: &str,
    holding: &str,
    headers: &HeaderMap,
) -> Result<&'a T, BusinessError> {
    let context = unique_request_header(headers, "x-erpx-context-company")?;
    let requested = if context.is_none() {
        let mut values = headers.get_all("x-erpx-requested-company").iter();
        match (values.next(), values.next()) {
            (Some(value), None) => value.to_str().ok(),
            _ => None,
        }
    } else {
        None
    };
    let hint = context.or(requested);
    if let Some(target) =
        hint.and_then(|company| targets.get(&(host.into(), holding.into(), company.into())))
    {
        return Ok(target);
    }
    let mut candidates = targets.iter().filter(|((h, s, _), _)| h == host && s == holding);
    let (_, target) = candidates.next().ok_or_else(missing)?;
    if candidates.next().is_some() {
        return Err(if hint.is_some() {
            scope_conflict()
        } else {
            company_required()
        });
    }
    Ok(target)
}

fn pick_target_deferred<'a, T>(
    targets: &'a BTreeMap<(String, String, String), T>,
    host: &str,
    holding: &str,
    headers: &HeaderMap,
) -> Result<(&'a T, Result<(), BusinessError>), BusinessError> {
    match pick_target(targets, host, holding, headers) {
        Ok(target) => Ok((target, Ok(()))),
        Err(error) => {
            let target = targets
                .iter()
                .find(|((h, s, _), _)| h == host && s == holding)
                .map(|(_, target)| target)
                .ok_or_else(missing)?;
            Ok((target, Err(error)))
        }
    }
}

fn ensure_scope_headers(headers: &HeaderMap) -> Result<Option<String>, BusinessError> {
    let context = unique_request_header(headers, "x-erpx-context-company")?;
    let requested = unique_request_header(headers, "x-erpx-requested-company")?;
    if matches!((&context, &requested), (Some(a), Some(b)) if a != b) {
        return Err(scope_conflict());
    }
    Ok(context.or(requested).map(str::to_owned))
}

fn reject_conditional_headers(headers: &HeaderMap) -> Result<(), BusinessError> {
    for name in [
        "if-none-match",
        "if-match",
        "if-modified-since",
        "if-unmodified-since",
        "if-range",
    ] {
        if headers.contains_key(HeaderName::from_static(name)) {
            return Err(invalid(
                "Conditional cache validators are not accepted on this read.",
            ));
        }
    }
    Ok(())
}

fn deferred_scope(
    selection: Result<(), BusinessError>,
    hint: Result<Option<String>, BusinessError>,
    company: &str,
) -> Result<(), BusinessError> {
    let hint = hint?;
    selection?;
    if hint.is_some_and(|value| value != company) {
        return Err(scope_conflict());
    }
    Ok(())
}

fn scope_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_SCOPE_CONFLICT",
        "This record scope is not available to your assignment.",
    )
}

fn tenant_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_LEN
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn ensure_scope_selectors(
    company: &str,
    holding: &str,
    branch: Option<&str>,
    department: Option<&str>,
    query: &Query,
) -> Result<(), BusinessError> {
    for filter in query.filters() {
        let scope = match filter.field.as_str() {
            "company_id" | "companyId" => Some(Some(company)),
            "holding_id" | "holdingId" => Some(Some(holding)),
            "branch_id" | "branchId" => Some(branch),
            "department_id" | "departmentId" => Some(department),
            _ => None,
        };
        let Some(scope) = scope else { continue };
        let conflict = match (scope, filter.op) {
            (Some(scope), Op::Eq | Op::In) => filter
                .values
                .iter()
                .any(|value| !matches!(value, Val::Text(text) if text == scope)),
            (Some(_), _) => true,
            (None, Op::Eq) => filter.values.iter().any(|value| match value {
                Val::Null => false,
                Val::Text(text) => !tenant_id_ok(text),
                _ => true,
            }),
            (None, Op::In) => filter.values.iter().any(|value| match value {
                Val::Text(text) => !tenant_id_ok(text),
                _ => true,
            }),
            (None, _) => true,
        };
        if conflict {
            return Err(scope_denied());
        }
    }
    Ok(())
}

fn validated_workspace(
    mut workspace: HoldingWorkspaceRequest,
    expected_company: &CompanyId,
) -> Result<HoldingWorkspaceRequest, BusinessError> {
    workspace.mutation = false;
    if workspace.company_id != *expected_company {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "WORKSPACE_QUERY_SCOPE_REQUIRED",
            "Use the current Company.",
        ));
    }
    Ok(workspace)
}

async fn after_tx<T, U, Tx, Run, Fut>(tx: Tx, run: Run) -> Result<U, Error>
where
    Tx: Future<Output = Result<T, Error>>,
    Run: FnOnce(T) -> Fut,
    Fut: Future<Output = Result<U, Error>>,
{
    let prepared = tx.await?;
    run(prepared).await
}

struct Prepared {
    broker: Arc<Broker>,
    actor: Actor,
    query: Query,
    trusted: TrustedActor,
    policy: Arc<dyn PublishedBindingPort>,
    identity: RequestIdentity,
}

struct PreparedDiscovery {
    actor: Actor,
    target: Target,
    key: WorkspaceBindingKey,
    trusted: TrustedActor,
    policy: Arc<dyn PublishedBindingPort>,
    identity: RequestIdentity,
}

fn target_part_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_TARGET_LEN
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn binding_part_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 180
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

fn discovery_key(
    dto: &WorkspaceBindingDiscoveryRequestDto,
) -> Result<(Target, WorkspaceBindingKey), BusinessError> {
    if !target_part_ok(&dto.target.app)
        || !target_part_ok(&dto.target.module)
        || !target_part_ok(&dto.target.record_type)
        || !binding_part_ok(&dto.workspace_id)
        || !binding_part_ok(&dto.menu_id)
    {
        return Err(invalid("Use a valid bounded workspace binding identity."));
    }
    Ok((
        Target {
            app: dto.target.app.clone(),
            module: dto.target.module.clone(),
            record_type: dto.target.record_type.clone(),
        },
        WorkspaceBindingKey {
            workspace_id: dto.workspace_id.clone(),
            menu_id: dto.menu_id.clone(),
        },
    ))
}

fn ensure_bound_discovery(
    dto: &WorkspaceBindingDiscoveryResponseDto,
) -> Result<(), BusinessError> {
    if dto.fields.is_empty()
        || dto.fields.len() > MAX_DISCOVERY_FIELDS
        || !target_part_ok(&dto.target.app)
        || !target_part_ok(&dto.target.module)
        || !target_part_ok(&dto.target.record_type)
        || !binding_part_ok(&dto.workspace_id)
        || !binding_part_ok(&dto.menu_id)
    {
        return Err(owner_unavailable());
    }
    let mut names: BTreeSet<&str> = BTreeSet::new();
    for field in &dto.fields {
        let label_ok = !field.label.trim().is_empty()
            && field.label.chars().count() <= MAX_LABEL_LEN
            && !field.label.chars().any(char::is_control);
        let name_ok = !field.name.is_empty()
            && field.name.chars().count() <= MAX_FIELD_LEN
            && field
                .name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
        if !name_ok || !label_ok || !names.insert(field.name.as_str()) {
            return Err(owner_unavailable());
        }
    }
    Ok(())
}

fn require_bindings(bindings: &BTreeMap<Target, WorkspaceBindingKey>) -> Result<(), BusinessError> {
    if bindings.is_empty() {
        return Err(policy_denied());
    }
    let mut keys: Vec<&WorkspaceBindingKey> = Vec::with_capacity(bindings.len());
    let mut workspace_id: Option<&str> = None;
    for (target, key) in bindings {
        if !target_part_ok(&target.app)
            || !target_part_ok(&target.module)
            || !target_part_ok(&target.record_type)
            || !binding_part_ok(&key.workspace_id)
            || !binding_part_ok(&key.menu_id)
            || keys.contains(&key)
        {
            return Err(policy_denied());
        }
        match workspace_id {
            None => workspace_id = Some(key.workspace_id.as_str()),
            Some(expected) if expected != key.workspace_id => return Err(policy_denied()),
            _ => {}
        }
        keys.push(key);
    }
    Ok(())
}

#[derive(Clone)]
pub struct WorkspaceQueryHttpService {
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub broker: Option<Arc<Broker>>,
    pub pool: Option<DatabasePool>,
    pub bindings: BTreeMap<Target, WorkspaceBindingKey>,
    pub binding_port: Option<Arc<dyn PublishedBindingPort>>,
    pub clock: Arc<dyn Clock + Send + Sync>,
}

impl WorkspaceQueryHttpService {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        company: CompanyId,
        broker: Option<Arc<Broker>>,
        bindings: BTreeMap<Target, WorkspaceBindingKey>,
        binding_port: Option<Arc<dyn PublishedBindingPort>>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            authorizer,
            holding,
            company,
            broker,
            pool: None,
            bindings,
            binding_port,
            clock,
        }
    }

    pub fn request_scoped(
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        company: CompanyId,
        pool: DatabasePool,
        bindings: BTreeMap<Target, WorkspaceBindingKey>,
        binding_port: Option<Arc<dyn PublishedBindingPort>>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            authorizer,
            holding,
            company,
            broker: None,
            pool: Some(pool),
            bindings,
            binding_port,
            clock,
        }
    }

    pub fn company_id(&self) -> &CompanyId {
        &self.company
    }

    fn broker_for_request(
        &self,
        current: &AuthorizedWorkContext,
    ) -> Result<Arc<Broker>, BusinessError> {
        match (&self.pool, &self.broker) {
            (Some(pool), None) => {
                let owners = crate::workspace_query::registration::owners_for_request(
                    pool.clone(),
                    current,
                    &self.bindings,
                )?;
                broker_from_owners(owners, &self.bindings)
            }
            (None, Some(_)) => broker_or_denied(&self.broker),
            _ => Err(broker_unavailable()),
        }
    }

    fn prepare(
        &self,
        current: &AuthorizedWorkContext,
        dto: WorkspaceQueryRequestDto,
    ) -> Result<Prepared, BusinessError> {
        let identity = require_query_read(current)?;
        if current.holding_id() != &self.holding
            || current.selection().workspace().company_id != self.company
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "WORKSPACE_QUERY_SCOPE_REQUIRED",
                "Use the current Company.",
            ));
        }
        let policy = require_policy(&self.binding_port)?;
        require_bindings(&self.bindings)?;
        let trusted = TrustedActor::from_context(current)?;
        let actor = Actor::from_work_context(current)?;
        let query = Query::try_from(dto)?;
        ensure_scope_selectors(
            actor.company_id(),
            actor.holding_id(),
            actor.branch_id(),
            actor.department_id(),
            &query,
        )?;
        let broker = self.broker_for_request(current)?;
        Ok(Prepared {
            broker,
            actor,
            query,
            trusted,
            policy,
            identity,
        })
    }

    pub async fn read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        dto: WorkspaceQueryRequestDto,
    ) -> Result<WorkspaceQueryResponseDto, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let service = self.clone();
        let module = dto.target.module.clone();
        let host = host.to_owned();
        let proof_live = proof.clone();
        let proof_fresh = proof.clone();
        let selected_slot: Arc<Mutex<Option<HoldingWorkspaceRequest>>> =
            Arc::new(Mutex::new(None));
        after_tx(
            service.authorizer.execute_with_sources_deferred(
                &host,
                proof,
                {
                    let slot = selected_slot.clone();
                    let expected = expected_company.clone();
                    move || {
                        let selected = validated_workspace(workspace()?, &expected)?;
                        let mut slot = slot.lock().map_err(|_| authority_denied())?;
                        *slot = Some(selected.clone());
                        Ok(selected)
                    }
                },
                query_access(module.clone()),
                WorkspaceQuerySources,
                {
                    let service = service.clone();
                    move |_connection, current| {
                        let service = service.clone();
                        let dto = dto.clone();
                        let prepared = service.prepare(current, dto);
                        Box::pin(async move {
                            prepared.map_err(PgTransactionError::Business)
                        })
                    }
                },
            ),
            {
                let service = service.clone();
                let slot = selected_slot.clone();
                let expected = expected_company.clone();
                let host = host.clone();
                move |prepared| async move {
                    let selected = {
                        let mut slot = slot
                            .lock()
                            .map_err(|_| PgTransactionError::Business(authority_denied()))?;
                        slot.take()
                            .ok_or_else(|| PgTransactionError::Business(authority_denied()))?
                    };
                    let live: Arc<dyn ActorAuthorityPort> = Arc::new(
                        PgActorAuthorityPort::new(
                            service.authorizer.clone(),
                            service.holding.clone(),
                            host.clone(),
                            proof_live,
                            selected.clone(),
                        )
                        .map_err(PgTransactionError::Business)?,
                    );
                    let authorizer = WorkspaceQueryAuthorizer::new_with_live_authority(
                        prepared.trusted.clone(),
                        service.bindings.clone(),
                        prepared.policy.clone(),
                        live,
                    )
                    .map_err(PgTransactionError::Business)?;
                    let identity = prepared.identity.clone();
                    let fresh_identity = service
                        .authorizer
                        .execute_with_sources_deferred(
                            &host,
                            proof_fresh,
                            {
                                let selected = selected.clone();
                                let expected = expected.clone();
                                move || validated_workspace(selected, &expected)
                            },
                            query_access(module),
                            WorkspaceQuerySources,
                            |_connection, current| {
                                Box::pin(async move {
                                    require_query_read(current)
                                        .map_err(PgTransactionError::Business)
                                })
                            },
                        )
                        .await?;
                    identity
                        .ensure_same(&fresh_identity)
                        .map_err(PgTransactionError::Business)?;
                    let target = prepared.query.target();
                    let captured = Arc::new(Mutex::new(CapturedFacts::default()));
                    let capturing = CapturingAuth {
                        inner: &authorizer,
                        facts: captured.clone(),
                    };
                    let mut answer = prepared
                        .broker
                        .run(
                            &capturing,
                            &capturing,
                            &capturing,
                            &prepared.actor,
                            &prepared.query,
                            service.clock.as_ref(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                    let (admitted_menu, admitted_record, admitted_field) =
                        admitted_facts(&captured)?;
                    let after_menu = authorizer
                        .menu(&prepared.actor, target)
                        .await
                        .map_err(PgTransactionError::Business)?;
                    let after_record = authorizer
                        .record(&prepared.actor, target)
                        .await
                        .map_err(PgTransactionError::Business)?;
                    let after_field = authorizer
                        .field(&prepared.actor, target, service.clock.now().get())
                        .await
                        .map_err(PgTransactionError::Business)?;
                    let remask = revalidate_delivery(
                        &admitted_menu,
                        &after_menu,
                        &admitted_field,
                        &after_field,
                        &prepared.query,
                    )
                    .map_err(PgTransactionError::Business)?;
                    ensure_same_scope(&admitted_record, &after_record)
                        .map_err(PgTransactionError::Business)?;
                    ensure_current_record(&after_record, prepared.actor.company_id())
                        .map_err(PgTransactionError::Business)?;
                    apply_remask(&mut answer, &remask);
                    ensure_bound_answer(&answer, &prepared.query)
                        .map_err(PgTransactionError::Business)?;
                    Ok(WorkspaceQueryResponseDto::from(answer))
                }
            },
        )
        .await
    }

    fn prepare_discovery(
        &self,
        current: &AuthorizedWorkContext,
        dto: WorkspaceBindingDiscoveryRequestDto,
    ) -> Result<PreparedDiscovery, BusinessError> {
        let identity = require_query_read(current)?;
        if current.holding_id() != &self.holding
            || current.selection().workspace().company_id != self.company
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "WORKSPACE_QUERY_SCOPE_REQUIRED",
                "Use the current Company.",
            ));
        }
        let policy = require_policy(&self.binding_port)?;
        require_bindings(&self.bindings)?;
        let trusted = TrustedActor::from_context(current)?;
        let actor = Actor::from_work_context(current)?;
        let (target, key) = discovery_key(&dto)?;
        Ok(PreparedDiscovery {
            actor,
            target,
            key,
            trusted,
            policy,
            identity,
        })
    }

    pub async fn discover<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        dto: WorkspaceBindingDiscoveryRequestDto,
    ) -> Result<WorkspaceBindingDiscoveryResponseDto, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        discovery_key(&dto).map_err(PgTransactionError::Business)?;
        let expected_company = self.company.clone();
        let service = self.clone();
        let module = dto.target.module.clone();
        let host = host.to_owned();
        let proof_live = proof.clone();
        let proof_fresh = proof.clone();
        let selected_slot: Arc<Mutex<Option<HoldingWorkspaceRequest>>> =
            Arc::new(Mutex::new(None));
        after_tx(
            service.authorizer.execute_with_sources_deferred(
                &host,
                proof,
                {
                    let slot = selected_slot.clone();
                    let expected = expected_company.clone();
                    move || {
                        let selected = validated_workspace(workspace()?, &expected)?;
                        let mut slot = slot.lock().map_err(|_| authority_denied())?;
                        *slot = Some(selected.clone());
                        Ok(selected)
                    }
                },
                query_access(module.clone()),
                WorkspaceQuerySources,
                {
                    let service = service.clone();
                    move |_connection, current| {
                        let service = service.clone();
                        let dto = dto.clone();
                        let prepared = service.prepare_discovery(current, dto);
                        Box::pin(async move {
                            prepared.map_err(PgTransactionError::Business)
                        })
                    }
                },
            ),
            {
                let service = service.clone();
                let slot = selected_slot.clone();
                let expected = expected_company.clone();
                let host = host.clone();
                move |prepared| async move {
                    let selected = {
                        let mut slot = slot
                            .lock()
                            .map_err(|_| PgTransactionError::Business(authority_denied()))?;
                        slot.take()
                            .ok_or_else(|| PgTransactionError::Business(authority_denied()))?
                    };
                    let live: Arc<dyn ActorAuthorityPort> = Arc::new(
                        PgActorAuthorityPort::new(
                            service.authorizer.clone(),
                            service.holding.clone(),
                            host.clone(),
                            proof_live,
                            selected.clone(),
                        )
                        .map_err(PgTransactionError::Business)?,
                    );
                    let authorizer = WorkspaceQueryAuthorizer::new_with_live_authority(
                        prepared.trusted.clone(),
                        service.bindings.clone(),
                        prepared.policy.clone(),
                        live,
                    )
                    .map_err(PgTransactionError::Business)?;
                    let identity = prepared.identity.clone();
                    let fresh_identity = service
                        .authorizer
                        .execute_with_sources_deferred(
                            &host,
                            proof_fresh,
                            {
                                let selected = selected.clone();
                                let expected = expected.clone();
                                move || validated_workspace(selected, &expected)
                            },
                            query_access(module),
                            WorkspaceQuerySources,
                            |_connection, current| {
                                Box::pin(async move {
                                    require_query_read(current)
                                        .map_err(PgTransactionError::Business)
                                })
                            },
                        )
                        .await?;
                    identity
                        .ensure_same(&fresh_identity)
                        .map_err(PgTransactionError::Business)?;
                    let first = authorizer
                        .discover(
                            &prepared.actor,
                            &prepared.target,
                            &prepared.key,
                            service.clock.now().get(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                    let Some(first) = first else {
                        return Err(PgTransactionError::Business(menu_denied()));
                    };
                    let second = authorizer
                        .discover(
                            &prepared.actor,
                            &prepared.target,
                            &prepared.key,
                            service.clock.now().get(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                    if second.as_ref() != Some(&first) {
                        return Err(PgTransactionError::Business(stale_scope()));
                    }
                    let dto = WorkspaceBindingDiscoveryResponseDto::from(first);
                    ensure_bound_discovery(&dto).map_err(PgTransactionError::Business)?;
                    Ok(dto)
                }
            },
        )
        .await
    }
}

pub struct WorkspaceQueryHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub service: Arc<WorkspaceQueryHttpService>,
}

pub struct WorkspaceQueryHttpRegistration {
    pub host: String,
    pub holding_slug: String,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub bindings: BTreeMap<Target, WorkspaceBindingKey>,
    pub binding_port: Option<Arc<dyn PublishedBindingPort>>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub owners: Vec<(Target, Arc<dyn OwnerQuery>)>,
}

fn configuration() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_QUERY_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

impl WorkspaceQueryHttpRegistration {
    pub fn into_target(self) -> Result<WorkspaceQueryHttpTarget, BusinessError> {
        if self.host.is_empty() || self.holding_slug.is_empty() || self.owners.is_empty() {
            return Err(configuration());
        }
        require_bindings(&self.bindings).map_err(|_| configuration())?;
        let mut owners: BTreeMap<Target, Arc<dyn OwnerQuery>> = BTreeMap::new();
        for (target, owner) in self.owners {
            if owners.insert(target, owner).is_some() {
                return Err(configuration());
            }
        }
        let broker = Broker::try_new(owners).map_err(|_| configuration())?;
        Ok(WorkspaceQueryHttpTarget {
            host: self.host,
            holding_slug: self.holding_slug,
            service: Arc::new(WorkspaceQueryHttpService::new(
                self.authorizer,
                self.holding,
                self.company,
                Some(Arc::new(broker)),
                self.bindings,
                self.binding_port,
                self.clock,
            )),
        })
    }
}

pub struct WorkspaceQueryHttpRequestRegistration {
    pub host: String,
    pub holding_slug: String,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub pool: DatabasePool,
    pub bindings: BTreeMap<Target, WorkspaceBindingKey>,
    pub binding_port: Option<Arc<dyn PublishedBindingPort>>,
    pub clock: Arc<dyn Clock + Send + Sync>,
}

impl WorkspaceQueryHttpRequestRegistration {
    pub fn new(
        host: String,
        holding_slug: String,
        holding: HoldingId,
        company: CompanyId,
        authorizer: Arc<HoldingWorkAuthorizer>,
        pool: DatabasePool,
        bindings: BTreeMap<Target, WorkspaceBindingKey>,
        binding_port: Option<Arc<dyn PublishedBindingPort>>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            host,
            holding_slug,
            holding,
            company,
            authorizer,
            pool,
            bindings,
            binding_port,
            clock,
        }
    }

    pub fn into_target(self) -> Result<WorkspaceQueryHttpTarget, BusinessError> {
        if self.host.is_empty() || self.holding_slug.is_empty() || self.bindings.is_empty() {
            return Err(configuration());
        }
        require_bindings(&self.bindings).map_err(|_| configuration())?;
        Ok(WorkspaceQueryHttpTarget {
            host: self.host,
            holding_slug: self.holding_slug,
            service: Arc::new(WorkspaceQueryHttpService::request_scoped(
                self.authorizer,
                self.holding,
                self.company,
                self.pool,
                self.bindings,
                self.binding_port,
                self.clock,
            )),
        })
    }
}

struct QueryState {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: BTreeMap<(String, String, String), WorkspaceQueryHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn broker_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_BROKER_UNAVAILABLE",
        "Workspace query is unavailable for this Company.",
    )
}

fn broker_or_denied(broker: &Option<Arc<Broker>>) -> Result<Arc<Broker>, BusinessError> {
    broker.clone().ok_or_else(broker_unavailable)
}

fn broker_from_owners(
    owners: Vec<(Target, Arc<dyn OwnerQuery>)>,
    bindings: &BTreeMap<Target, WorkspaceBindingKey>,
) -> Result<Arc<Broker>, BusinessError> {
    if owners.is_empty() {
        return Err(broker_unavailable());
    }
    let mut by_target: BTreeMap<Target, Arc<dyn OwnerQuery>> = BTreeMap::new();
    for (target, owner) in owners {
        if !bindings.contains_key(&target) {
            return Err(broker_unavailable());
        }
        if by_target.insert(target, owner).is_some() {
            return Err(broker_unavailable());
        }
    }
    Broker::try_new(by_target)
        .map(|broker| Arc::new(broker))
        .map_err(|_| broker_unavailable())
}

fn broker_source_count(broker: &Option<Arc<Broker>>, pool: &Option<DatabasePool>) -> usize {
    broker.is_some() as usize + pool.is_some() as usize
}

pub fn workspace_query_http_router(
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<WorkspaceQueryHttpTarget>,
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
            || broker_source_count(&target.service.broker, &target.service.pool) != 1
            || configured.insert(key, target).is_some()
        {
            return Err(configuration());
        }
    }
    if configured.is_empty() {
        return Err(invalid("Configure at least one workspace query Holding target."));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/workspace/query",
            post(read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/workspace/binding",
            post(discover_binding),
        )
        .with_state(Arc::new(QueryState {
            policy,
            scopes,
            targets: configured,
        })))
}

async fn read(
    State(state): State<Arc<QueryState>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    body: Result<Json<WorkspaceQueryRequestDto>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let result = async {
        let dto = body
            .map(|Json(dto)| dto)
            .map_err(|_| invalid("Use a valid bounded workspace query."))?;
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let (target, target_selection) =
            pick_target_deferred(&state.targets, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        let hint = ensure_scope_headers(&headers);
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
        reject_conditional_headers(&headers)?;
        let (branch, department) = state.scopes.slugs(&headers)?.clone();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let service = target.service.clone();
        service
            .read(host, inbound.into_proof(), move || {
                deferred_scope(target_selection, hint, company.as_str())?;
                captured.resolve_read(company)
            }, dto)
            .await
    }
    .await;
    respond(result)
}

async fn discover_binding(
    State(state): State<Arc<QueryState>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    body: Result<Json<WorkspaceBindingDiscoveryRequestDto>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let result = async {
        let dto = body
            .map(|Json(dto)| dto)
            .map_err(|_| invalid("Use a valid bounded workspace binding identity."))?;
        let host = unique_request_header(&headers, "host")?.ok_or_else(missing)?;
        let (target, target_selection) =
            pick_target_deferred(&state.targets, host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        let hint = ensure_scope_headers(&headers);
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
        reject_conditional_headers(&headers)?;
        let (branch, department) = state.scopes.slugs(&headers)?.clone();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let service = target.service.clone();
        service
            .discover(host, inbound.into_proof(), move || {
                deferred_scope(target_selection, hint, company.as_str())?;
                captured.resolve_read(company)
            }, dto)
            .await
    }
    .await;
    respond_binding(result)
}

fn respond_binding(result: Result<WorkspaceBindingDiscoveryResponseDto, Error>) -> Response {
    let mut response = match result {
        Ok(data) => Json(data).into_response(),
        Err(PgTransactionError::Business(error)) => {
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
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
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

fn respond(result: Result<WorkspaceQueryResponseDto, Error>) -> Response {
    let mut response = match result {
        Ok(data) => Json(data).into_response(),
        Err(PgTransactionError::Business(error)) => {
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
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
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
    use std::collections::BTreeSet;

    fn dto_json(extra: &str) -> String {
        format!(
            r#"{{"target":{{"app":"finance","module":"invoices","recordType":"invoice"}},"fields":["total","secret"],"filters":[{{"field":"status","op":"in","values":["open","closed"]}}],"sorts":[{{"field":"total","descending":true}}],"limit":10,"offset":0{extra}}}"#
        )
    }

    #[test]
    fn valid_dto_converts_to_bounded_query() {
        let dto: WorkspaceQueryRequestDto = serde_json::from_str(&dto_json("")).unwrap();
        let query = Query::try_from(dto).unwrap();
        assert_eq!(query.fields(), ["total", "secret"]);
        assert_eq!(query.filters()[0].op, Op::In);
        assert_eq!(
            query.filters()[0].values,
            [Val::Text("open".into()), Val::Text("closed".into())]
        );
        assert_eq!(query.limit(), 10);
    }

    #[test]
    fn shared_query_constants_match_domain_constants() {
        use erpx_contracts::workspace::query as shared;
        assert_eq!(shared::MAX_FIELDS, crate::workspace_query::MAX_FIELDS);
        assert_eq!(shared::MAX_FILTERS, crate::workspace_query::MAX_FILTERS);
        assert_eq!(shared::MAX_SORTS, crate::workspace_query::MAX_SORTS);
        assert_eq!(shared::MAX_IN, crate::workspace_query::MAX_IN);
        assert_eq!(shared::MAX_LIMIT, crate::workspace_query::MAX_LIMIT);
        assert_eq!(shared::MAX_OFFSET, crate::workspace_query::MAX_OFFSET);
        assert_eq!(shared::MAX_GROUPS, crate::workspace_query::MAX_GROUPS);
        assert_eq!(shared::MIN_CELL, crate::workspace_query::MIN_CELL);
        assert_eq!(shared::MAX_ID_LEN, crate::workspace_query::MAX_ID_LEN);
        assert_eq!(shared::MAX_TARGET_LEN, crate::workspace_query::MAX_TARGET_LEN);
        assert_eq!(shared::MAX_FIELD_LEN, crate::workspace_query::MAX_FIELD_LEN);
        assert_eq!(shared::MAX_TEXT_LEN, crate::workspace_query::MAX_TEXT_LEN);
        assert_eq!(shared::MAX_ROLES, crate::workspace_query::MAX_ROLES);
        assert_eq!(shared::MAX_LABEL_LEN, crate::workspace_query::MAX_LABEL_LEN);
        assert_eq!(
            shared::MAX_DISCOVERY_FIELDS,
            crate::workspace_query::MAX_DISCOVERY_FIELDS
        );
    }

    #[test]
    fn dto_rejects_user_scope_claims() {
        for claim in [
            r#","userId":"u1""#,
            r#","holdingId":"h1""#,
            r#","companyId":"c1""#,
            r#","branchId":"b1""#,
            r#","departmentId":"d1""#,
            r#","sessionId":"s1""#,
            r#","role":"admin""#,
            r#","roles":["admin"]"#,
        ] {
            assert!(
                serde_json::from_str::<WorkspaceQueryRequestDto>(&dto_json(claim)).is_err(),
                "claim must be rejected: {claim}"
            );
        }
    }

    #[test]
    fn dto_rejects_fractional_and_unbounded_values() {
        let fractional = dto_json("").replace("\"closed\"", "1.5");
        assert!(serde_json::from_str::<WorkspaceQueryRequestDto>(&fractional).is_err());
        let dto: WorkspaceQueryRequestDto = serde_json::from_str(
            &dto_json("").replace("\"limit\":10", "\"limit\":101"),
        )
        .unwrap();
        assert!(Query::try_from(dto).is_err());
        let empty_fields: WorkspaceQueryRequestDto = serde_json::from_str(
            r#"{"target":{"app":"a","module":"m","recordType":"r"},"fields":[],"limit":1}"#,
        )
        .unwrap();
        assert!(Query::try_from(empty_fields).is_err());
    }

    #[test]
    fn masks_are_applied_before_json() {
        let mut row = Row {
            values: BTreeMap::new(),
            masked: BTreeSet::new(),
        };
        row.values.insert("total".into(), Val::Int(42));
        row.values.insert("secret".into(), Val::Text("leaked".into()));
        row.masked.insert("secret".into());
        let dto = WorkspaceQueryResponseDto::from(Answer::Rows(vec![row]));
        let json = serde_json::to_value(&dto).unwrap();
        let rows = json["rows"].as_array().unwrap();
        assert_eq!(rows[0]["values"]["total"], 42);
        assert_eq!(rows[0]["values"]["secret"], serde_json::Value::Null);
        assert_eq!(rows[0]["masked"][0], "secret");
        assert!(!json.to_string().contains("leaked"));
    }

    #[test]
    fn cells_serialize_suppression() {
        let dto = WorkspaceQueryResponseDto::from(Answer::Cells(crate::workspace_query::Cells {
            items: vec![Cell {
                group: Some(Val::Text("open".into())),
                count: 9,
                value: Some(Val::Int(3)),
            }],
            suppressed: true,
        }));
        let json = serde_json::to_value(&dto).unwrap();
        assert_eq!(json["kind"], "cells");
        assert_eq!(json["cells"][0]["count"], 9);
        assert_eq!(json["suppressed"], true);
    }

    #[test]
    fn absent_broker_is_explicit_denial() {
        let error = broker_or_denied(&None).err().unwrap();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "WORKSPACE_QUERY_BROKER_UNAVAILABLE");
    }

    #[test]
    fn present_broker_passes_presence_check() {
        let broker = Arc::new(Broker::new(BTreeMap::new()));
        let returned = broker_or_denied(&Some(broker.clone())).unwrap();
        assert!(Arc::ptr_eq(&returned, &broker));
    }

    #[test]
    fn authority_denied_is_forbidden() {
        let error = authority_denied();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "WORKSPACE_QUERY_AUTHORITY_UNAVAILABLE");
    }

    #[test]
    fn query_access_admits_at_beta_destination_with_exact_read_permission() {
        use erpx_identity_access_server::public::work_admission::beta_destination_allowed;
        for module in ["invoices", "orders"] {
            let access = query_access(module.into());
            assert!(access.api);
            assert_eq!(access.module.as_deref(), Some(module));
            assert_eq!(access.destination, QUERY_DESTINATION);
            assert!(beta_destination_allowed(&access.destination, access.api));
            assert!(!beta_destination_allowed(&access.destination, false));
            match &access.permission {
                WorkPermissionRequirement::Exact(permission) => {
                    assert_eq!(permission.as_str(), QUERY_READ);
                    assert!(access
                        .permission
                        .is_satisfied_by(&BTreeSet::from([QUERY_READ.to_string()])));
                    assert!(!access
                        .permission
                        .is_satisfied_by(&BTreeSet::from([QUERY_DESTINATION.to_string()])));
                    assert!(!access.permission.is_satisfied_by(&BTreeSet::new()));
                }
                _ => panic!("workspace query access must require the exact read permission"),
            }
        }
        assert!(!beta_destination_allowed(QUERY_READ, true));
    }

    #[test]
    fn post_revalidation_rejects_changed_identity_and_stale_record() {
        fn fresh_record(admitted: bool, company_id: &str) -> RecordFacts {
            RecordFacts {
                admitted,
                holding_id: "h1".into(),
                company_id: company_id.into(),
                branch_id: None,
                department_id: None,
                version: 1,
            }
        }

        let before = RequestIdentity {
            user_id: "u1".into(),
            session_id: "s1".into(),
            holding_id: "h1".into(),
            company_id: "c1".into(),
            branch_id: Some("b1".into()),
            department_id: Some("d1".into()),
            assignment_id: "a1".into(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".into()),
            role: "tech".into(),
            revision: 1,
            role_revision: 1,
            identity_version: 1,
        };
        assert!(before.ensure_same(&before.clone()).is_ok());
        for changed in [
            RequestIdentity {
                user_id: "u2".into(),
                ..before.clone()
            },
            RequestIdentity {
                session_id: "s2".into(),
                ..before.clone()
            },
            RequestIdentity {
                holding_id: "h2".into(),
                ..before.clone()
            },
            RequestIdentity {
                company_id: "c2".into(),
                ..before.clone()
            },
        ] {
            let error = before.ensure_same(&changed).unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "WORKSPACE_QUERY_AUTHORITY_CHANGED");
        }

        assert!(ensure_current_record(&fresh_record(true, "c1"), "c1").is_ok());
        for stale in [fresh_record(false, "c1"), fresh_record(true, "c2")] {
            let error = ensure_current_record(&stale, "c1").unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "WORKSPACE_QUERY_RECORD_DENIED");
        }
    }

    #[test]
    fn scoped_revalidation_rejects_stale_menu_record_and_field() {
        fn record(company_id: &str, version: i64) -> RecordFacts {
            RecordFacts {
                admitted: true,
                holding_id: "h1".into(),
                company_id: company_id.into(),
                branch_id: None,
                department_id: None,
                version,
            }
        }
        let before = record("c1", 1);
        assert!(ensure_same_scope(&before, &record("c1", 1)).is_ok());
        for stale in [record("c2", 1), record("c1", 2)] {
            let error = ensure_same_scope(&before, &stale).unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "WORKSPACE_QUERY_SCOPE_STALE");
        }
        use crate::workspace_query::{Decision, MenuField};
        let menu = crate::workspace_query::MenuFacts {
            admitted: true,
            holding_id: "h1".into(),
            company_id: "c1".into(),
            version: 3,
            menu_version: 7,
            fields: BTreeMap::from([
                (
                    "total".into(),
                    MenuField {
                        readable: true,
                        masked: false,
                    },
                ),
                (
                    "secret".into(),
                    MenuField {
                        readable: true,
                        masked: false,
                    },
                ),
            ]),
        };
        let field = crate::workspace_query::FieldFacts {
            decisions: BTreeMap::from([
                ("total".into(), Decision::Share),
                ("secret".into(), Decision::Share),
            ]),
            effective_at: 42,
        };
        let rows_query = |json: &str| {
            Query::try_from(serde_json::from_str::<WorkspaceQueryRequestDto>(json).unwrap())
                .unwrap()
        };
        let detail = rows_query(
            r#"{"target":{"app":"finance","module":"invoices","recordType":"invoice"},"fields":["total"],"limit":10,"offset":5}"#,
        );
        assert!(revalidate_delivery(&menu, &menu, &field, &field, &detail).is_ok());
        let mut moved = menu.clone();
        moved.menu_version = 8;
        let error = revalidate_delivery(&menu, &moved, &field, &field, &detail).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_QUERY_SCOPE_STALE");
        let mut denied = menu.clone();
        denied.admitted = false;
        assert!(revalidate_delivery(&menu, &denied, &field, &field, &detail).is_err());
        let mut unrelated = menu.clone();
        unrelated.fields.get_mut("secret").unwrap().masked = true;
        assert!(revalidate_delivery(&menu, &unrelated, &field, &field, &detail).is_ok());
        let mut republished = field.clone();
        republished.effective_at = 43;
        let error =
            revalidate_delivery(&menu, &menu, &field, &republished, &detail).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_QUERY_SCOPE_STALE");
        let mut unrelated_decision = field.clone();
        unrelated_decision.decisions.insert("secret".into(), Decision::Masked);
        assert!(revalidate_delivery(&menu, &menu, &field, &unrelated_decision, &detail).is_ok());
    }

    #[test]
    fn delivery_revalidation_remasks_projection_and_denies_revoked_fields() {
        use crate::workspace_query::{Decision, MenuField};
        fn menu() -> crate::workspace_query::MenuFacts {
            crate::workspace_query::MenuFacts {
                admitted: true,
                holding_id: "h1".into(),
                company_id: "c1".into(),
                version: 3,
                menu_version: 7,
                fields: BTreeMap::from([
                    (
                        "total".into(),
                        MenuField {
                            readable: true,
                            masked: false,
                        },
                    ),
                    (
                        "status".into(),
                        MenuField {
                            readable: true,
                            masked: false,
                        },
                    ),
                    (
                        "amount".into(),
                        MenuField {
                            readable: true,
                            masked: false,
                        },
                    ),
                ]),
            }
        }
        fn facts() -> crate::workspace_query::FieldFacts {
            crate::workspace_query::FieldFacts {
                decisions: BTreeMap::from([
                    ("total".into(), Decision::Share),
                    ("status".into(), Decision::Share),
                    ("amount".into(), Decision::Share),
                ]),
                effective_at: 42,
            }
        }
        fn query(json: &str) -> Query {
            Query::try_from(serde_json::from_str::<WorkspaceQueryRequestDto>(json).unwrap())
                .unwrap()
        }
        let before_menu = menu();
        let before_field = facts();
        let detail = query(
            r#"{"target":{"app":"finance","module":"invoices","recordType":"invoice"},"fields":["total"],"filters":[{"field":"status","op":"eq","values":["open"]}],"limit":10,"offset":5}"#,
        );
        let mut masked_field = facts();
        masked_field
            .decisions
            .insert("total".into(), Decision::Masked);
        let remask =
            revalidate_delivery(&before_menu, &before_menu, &before_field, &masked_field, &detail)
                .unwrap();
        assert!(remask.contains("total"));
        let mut answer = Answer::Rows(vec![Row {
            values: BTreeMap::from([("total".into(), Val::Int(42))]),
            masked: BTreeSet::new(),
        }]);
        apply_remask(&mut answer, &remask);
        let Answer::Rows(rows) = &answer else { panic!("rows expected") };
        assert_eq!(rows[0].values["total"], Val::Null);
        assert!(rows[0].masked.contains("total"));
        assert!(ensure_bound_answer(&answer, &detail).is_ok());
        let mut masked_menu = menu();
        masked_menu.fields.get_mut("total").unwrap().masked = true;
        let remask =
            revalidate_delivery(&before_menu, &masked_menu, &before_field, &before_field, &detail)
                .unwrap();
        assert!(remask.contains("total"));
        let mut denied_field = facts();
        denied_field.decisions.insert("total".into(), Decision::Deny);
        let error =
            revalidate_delivery(&before_menu, &before_menu, &before_field, &denied_field, &detail)
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "WORKSPACE_QUERY_FIELD_DENIED");
        let mut revoked_menu = menu();
        revoked_menu.fields.get_mut("total").unwrap().readable = false;
        let error = revalidate_delivery(
            &before_menu,
            &revoked_menu,
            &before_field,
            &before_field,
            &detail,
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_QUERY_MENU_DENIED");
        let mut masked_filter = facts();
        masked_filter
            .decisions
            .insert("status".into(), Decision::Masked);
        let error = revalidate_delivery(
            &before_menu,
            &before_menu,
            &before_field,
            &masked_filter,
            &detail,
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_QUERY_FIELD_DENIED");
        let agg = query(
            r#"{"target":{"app":"finance","module":"invoices","recordType":"invoice"},"fields":[],"agg":{"kind":"sum","field":"amount","groupBy":"status"},"limit":10}"#,
        );
        let mut masked_measure = facts();
        masked_measure
            .decisions
            .insert("amount".into(), Decision::Masked);
        let error = revalidate_delivery(
            &before_menu,
            &before_menu,
            &before_field,
            &masked_measure,
            &agg,
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_QUERY_AGGREGATE_DENIED");
        let mut shared_again = facts();
        shared_again.decisions.insert("total".into(), Decision::Masked);
        let was_masked = revalidate_delivery(
            &before_menu,
            &before_menu,
            &shared_again,
            &before_field,
            &detail,
        )
        .unwrap();
        assert!(was_masked.is_empty());
    }

    struct NonePort;

    impl PublishedBindingPort for NonePort {
        fn load<'a>(
            &'a self,
            _company_id: &'a str,
            _key: &'a WorkspaceBindingKey,
        ) -> crate::workspace_query::Fut<'a, Option<crate::workspace_query::PublishedBinding>> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[test]
    fn request_identity_rejects_changed_user_or_session_on_fresh_recheck() {
        let first = RequestIdentity {
            user_id: "u1".into(),
            session_id: "s1".into(),
            holding_id: "h1".into(),
            company_id: "c1".into(),
            branch_id: Some("b1".into()),
            department_id: Some("d1".into()),
            assignment_id: "a1".into(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".into()),
            role: "tech".into(),
            revision: 1,
            role_revision: 1,
            identity_version: 1,
        };
        let second = RequestIdentity {
            user_id: "u2".into(),
            ..first.clone()
        };
        let error = first.ensure_same(&second).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "WORKSPACE_QUERY_AUTHORITY_CHANGED");
        let other_session = RequestIdentity {
            session_id: "s2".into(),
            ..first.clone()
        };
        assert!(first.ensure_same(&other_session).is_err());
        let other_holding = RequestIdentity {
            holding_id: "h2".into(),
            ..first.clone()
        };
        assert!(first.ensure_same(&other_holding).is_err());
        let other_company = RequestIdentity {
            company_id: "c2".into(),
            ..first.clone()
        };
        assert!(first.ensure_same(&other_company).is_err());
        assert!(first.ensure_same(&first).is_ok());
    }

    #[test]
    fn request_identity_rejects_changed_branch_department_or_assignment() {
        let first = RequestIdentity {
            user_id: "u1".into(),
            session_id: "s1".into(),
            holding_id: "h1".into(),
            company_id: "c1".into(),
            branch_id: Some("b1".into()),
            department_id: Some("d1".into()),
            assignment_id: "a1".into(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".into()),
            role: "tech".into(),
            revision: 1,
            role_revision: 1,
            identity_version: 1,
        };
        for changed in [
            RequestIdentity {
                branch_id: Some("b2".into()),
                ..first.clone()
            },
            RequestIdentity {
                branch_id: None,
                ..first.clone()
            },
            RequestIdentity {
                department_id: Some("d2".into()),
                ..first.clone()
            },
            RequestIdentity {
                department_id: None,
                ..first.clone()
            },
            RequestIdentity {
                assignment_id: "a2".into(),
                ..first.clone()
            },
        ] {
            let error = first.ensure_same(&changed).unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "WORKSPACE_QUERY_AUTHORITY_CHANGED");
        }
        assert!(first.ensure_same(&first.clone()).is_ok());
    }

    #[test]
    fn request_identity_rejects_changed_role_assignment_version_scope_or_revision() {
        let first = RequestIdentity {
            user_id: "u1".into(),
            session_id: "s1".into(),
            holding_id: "h1".into(),
            company_id: "c1".into(),
            branch_id: Some("b1".into()),
            department_id: Some("d1".into()),
            assignment_id: "a1".into(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".into()),
            role: "tech".into(),
            revision: 1,
            role_revision: 1,
            identity_version: 1,
        };
        for changed in [
            RequestIdentity {
                role: "viewer".into(),
                ..first.clone()
            },
            RequestIdentity {
                assignment_version: 2,
                ..first.clone()
            },
            RequestIdentity {
                assignment_scope: WorkScopeKind::Department,
                ..first.clone()
            },
            RequestIdentity {
                assignment_scope_node_id: Some("b2".into()),
                ..first.clone()
            },
            RequestIdentity {
                assignment_scope_node_id: None,
                ..first.clone()
            },
            RequestIdentity {
                revision: 2,
                ..first.clone()
            },
            RequestIdentity {
                role_revision: 2,
                ..first.clone()
            },
            RequestIdentity {
                identity_version: 2,
                ..first.clone()
            },
        ] {
            let error = first.ensure_same(&changed).unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "WORKSPACE_QUERY_AUTHORITY_CHANGED");
        }
        assert!(first.ensure_same(&first.clone()).is_ok());
    }

    #[test]
    fn duplicate_or_malformed_authority_headers_are_rejected() {
        use axum::http::HeaderName;
        for name in ["host", "origin", "x-erpx-context-company"] {
            let header = HeaderName::from_static(match name {
                "host" => "host",
                "origin" => "origin",
                _ => "x-erpx-context-company",
            });
            let mut headers = HeaderMap::new();
            headers.insert(header.clone(), HeaderValue::from_static("one"));
            assert!(unique_request_header(&headers, name).is_ok(), "{name}");
            headers.append(header, HeaderValue::from_static("two"));
            assert!(unique_request_header(&headers, name).is_err(), "{name}");
        }
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("host"),
            HeaderValue::from_bytes(&[0xff]).unwrap(),
        );
        assert!(unique_request_header(&headers, "host").is_err());
    }

    #[test]
    fn dto_rejects_forged_target_parts() {
        for forged in [
            dto_json("").replace("\"module\":\"invoices\"", "\"module\":\"invoices\\nadmin\""),
            dto_json("").replace("\"app\":\"finance\"", "\"app\":\"../finance\""),
            dto_json("").replace("\"recordType\":\"invoice\"", "\"recordType\":\"\""),
            dto_json("").replace(
                "\"recordType\":\"invoice\"",
                &format!("\"recordType\":\"{}\"", "r".repeat(129)),
            ),
        ] {
            let dto: WorkspaceQueryRequestDto = serde_json::from_str(&forged).unwrap();
            assert!(Query::try_from(dto).is_err(), "forged target must be rejected");
        }
    }

    #[test]
    fn missing_policy_port_is_denied() {
        let error = match require_policy(&None) {
            Ok(_) => panic!("missing policy port must be denied"),
            Err(error) => error,
        };
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "WORKSPACE_QUERY_POLICY_UNAVAILABLE");
    }

    #[test]
    fn present_policy_port_passes_presence_check_only() {
        let policy: Option<Arc<dyn PublishedBindingPort>> = Some(Arc::new(NonePort));
        assert!(require_policy(&policy).is_ok());
    }

    #[test]
    fn bindings_presence_check_requires_nonempty_map() {
        assert!(require_bindings(&BTreeMap::new()).is_err());
        let mut bindings = BTreeMap::new();
        bindings.insert(
            Target {
                app: "finance".into(),
                module: "invoices".into(),
                record_type: "invoice".into(),
            },
            WorkspaceBindingKey {
                workspace_id: "ws1".into(),
                menu_id: "menu1".into(),
            },
        );
        assert!(require_bindings(&bindings).is_ok());
    }

    #[test]
    fn bindings_reject_malformed_duplicated_and_foreign_keys() {
        fn target(app: &str, module: &str, record_type: &str) -> Target {
            Target {
                app: app.into(),
                module: module.into(),
                record_type: record_type.into(),
            }
        }
        fn key(workspace_id: &str, menu_id: &str) -> WorkspaceBindingKey {
            WorkspaceBindingKey {
                workspace_id: workspace_id.into(),
                menu_id: menu_id.into(),
            }
        }
        fn one(target: Target, key: WorkspaceBindingKey) -> BTreeMap<Target, WorkspaceBindingKey> {
            BTreeMap::from([(target, key)])
        }
        fn denied(bindings: &BTreeMap<Target, WorkspaceBindingKey>) {
            let error = require_bindings(bindings).unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "WORKSPACE_QUERY_POLICY_UNAVAILABLE");
        }

        let invoices = target("finance", "invoices", "invoice");
        let orders = target("sales", "orders", "order");
        assert!(require_bindings(&one(invoices.clone(), key("ws1", "menu1"))).is_ok());
        assert!(require_bindings(&BTreeMap::from([
            (invoices.clone(), key("ws1", "menu1")),
            (orders.clone(), key("ws1", "menu2")),
        ]))
        .is_ok());

        denied(&one(target("bad app", "invoices", "invoice"), key("ws1", "menu1")));
        denied(&one(target("finance", "invoices", ""), key("ws1", "menu1")));
        denied(&one(
            target("finance", "invoices", &"r".repeat(MAX_TARGET_LEN + 1)),
            key("ws1", "menu1"),
        ));
        denied(&one(invoices.clone(), key("ws 1", "menu1")));
        denied(&one(invoices.clone(), key("ws1", "menu 1")));
        denied(&one(invoices.clone(), key("", "menu1")));
        denied(&BTreeMap::from([
            (invoices.clone(), key("ws1", "menu1")),
            (orders.clone(), key("ws1", "menu1")),
        ]));
        denied(&BTreeMap::from([
            (invoices, key("ws1", "menu1")),
            (orders, key("ws2", "menu2")),
        ]));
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

    fn discovery_json(workspace_id: &str, menu_id: &str) -> String {
        format!(
            r#"{{"target":{{"app":"ops","module":"visits","recordType":"visit"}},"workspaceId":"{workspace_id}","menuId":"{menu_id}"}}"#
        )
    }

    #[test]
    fn discovery_dto_rejects_caller_supplied_authority() {
        let valid: WorkspaceBindingDiscoveryRequestDto =
            serde_json::from_str(&discovery_json("ws1", "menu1")).unwrap();
        assert_eq!(valid.workspace_id, "ws1");
        assert_eq!(valid.menu_id, "menu1");
        assert_eq!(valid.target.record_type, "visit");
        for claim in [
            r#","companyId":"c1""#,
            r#","holdingId":"h1""#,
            r#","userId":"u1""#,
            r#","sessionId":"s1""#,
            r#","roles":["admin"]"#,
            r#","permissions":["workspace.query.read"]"#,
        ] {
            let raw = discovery_json("ws1", "menu1");
            let mut tampered = raw[..raw.len() - 1].to_string();
            tampered.push_str(claim);
            tampered.push('}');
            assert!(
                serde_json::from_str::<WorkspaceBindingDiscoveryRequestDto>(&tampered).is_err(),
                "claim must be rejected: {claim}"
            );
        }
        let nested = discovery_json("ws1", "menu1")
            .replace("\"recordType\":\"visit\"", "\"recordType\":\"visit\",\"companyId\":\"c1\"");
        assert!(serde_json::from_str::<WorkspaceBindingDiscoveryRequestDto>(&nested).is_err());
    }

    #[test]
    fn discovery_key_rejects_malformed_target_and_identity() {
        let dto: WorkspaceBindingDiscoveryRequestDto =
            serde_json::from_str(&discovery_json("ws1", "menu1")).unwrap();
        let (target, key) = discovery_key(&dto).unwrap();
        assert_eq!(
            target,
            Target {
                app: "ops".to_string(),
                module: "visits".to_string(),
                record_type: "visit".to_string(),
            }
        );
        assert_eq!(
            key,
            WorkspaceBindingKey {
                workspace_id: "ws1".to_string(),
                menu_id: "menu1".to_string(),
            }
        );
        for (workspace_id, menu_id) in [
            ("".to_string(), "menu1".to_string()),
            ("ws 1".to_string(), "menu1".to_string()),
            ("ws1".to_string(), "".to_string()),
            ("ws1".to_string(), "menu 1".to_string()),
            ("w".repeat(181), "menu1".to_string()),
            ("ws1".to_string(), "m".repeat(181)),
        ] {
            let dto: WorkspaceBindingDiscoveryRequestDto =
                serde_json::from_str(&discovery_json(&workspace_id, &menu_id)).unwrap();
            let error = discovery_key(&dto).unwrap_err();
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(error.code, "WORKSPACE_QUERY_HTTP_INVALID");
        }
        for forged in [
            discovery_json("ws1", "menu1")
                .replace("\"app\":\"ops\"", "\"app\":\"../ops\""),
            discovery_json("ws1", "menu1")
                .replace("\"module\":\"visits\"", "\"module\":\"visits\\nadmin\""),
            discovery_json("ws1", "menu1")
                .replace("\"recordType\":\"visit\"", "\"recordType\":\"\""),
        ] {
            let dto: WorkspaceBindingDiscoveryRequestDto =
                serde_json::from_str(&forged).unwrap();
            assert!(discovery_key(&dto).is_err(), "forged target must be rejected");
        }
    }

    #[test]
    fn discovery_response_omits_privileged_metadata() {
        use crate::workspace_query::{DiscoveredBinding, DiscoveredField};
        let binding = DiscoveredBinding {
            target: Target {
                app: "ops".to_string(),
                module: "visits".to_string(),
                record_type: "visit".to_string(),
            },
            key: WorkspaceBindingKey {
                workspace_id: "ws1".to_string(),
                menu_id: "menu1".to_string(),
            },
            fields: vec![
                DiscoveredField {
                    name: "title".to_string(),
                    label: "Title".to_string(),
                    kind: MenuFieldKind::Text,
                    masked: false,
                },
                DiscoveredField {
                    name: "amount".to_string(),
                    label: "Amount".to_string(),
                    kind: MenuFieldKind::Money,
                    masked: true,
                },
            ],
            document_version: 2,
            menu_version: 3,
            pointer_version: 4,
            effective_at: 50,
        };
        let dto = WorkspaceBindingDiscoveryResponseDto::from(binding);
        assert!(ensure_bound_discovery(&dto).is_ok());
        assert_eq!(dto.workspace_id, "ws1");
        assert_eq!(dto.menu_id, "menu1");
        assert_eq!(dto.fields[0].kind, MenuFieldKindDto::Text);
        assert_eq!(dto.fields[1].kind, MenuFieldKindDto::Money);
        assert!(dto.fields[1].masked);
        let json = serde_json::to_value(&dto).unwrap();
        assert_eq!(json["target"]["recordType"], "visit");
        assert_eq!(json["fields"][0]["name"], "title");
        assert_eq!(json["fields"][1]["kind"], "money");
        let text = json.to_string();
        for denied in [
            "storage",
            "collection",
            "extensionField",
            "audience",
            "readAudience",
            "companyId",
            "holdingId",
            "documentVersion",
            "pointerVersion",
            "effectiveAt",
            "SELECT",
            "sql",
        ] {
            assert!(!text.contains(denied), "response must omit {denied}");
        }
    }

    #[test]
    fn bound_discovery_rejects_empty_duplicate_and_malformed_fields() {
        fn response(fields: Vec<DiscoveredFieldDto>) -> WorkspaceBindingDiscoveryResponseDto {
            WorkspaceBindingDiscoveryResponseDto {
                target: TargetDto {
                    app: "ops".to_string(),
                    module: "visits".to_string(),
                    record_type: "visit".to_string(),
                },
                workspace_id: "ws1".to_string(),
                menu_id: "menu1".to_string(),
                fields,
            }
        }
        fn field(name: &str, label: &str) -> DiscoveredFieldDto {
            DiscoveredFieldDto {
                name: name.to_string(),
                label: label.to_string(),
                kind: MenuFieldKindDto::Text,
                masked: false,
            }
        }
        assert!(ensure_bound_discovery(&response(vec![field("title", "Title")])).is_ok());
        for bad in [
            response(vec![]),
            response(vec![field("title", "Title"), field("title", "Again")]),
            response(vec![field("bad name", "Title")]),
            response(vec![field("", "Title")]),
            response(vec![field("title", "")]),
            response(vec![field("title", "Bad\u{1}label")]),
            response(vec![field("title", &"l".repeat(121))]),
            WorkspaceBindingDiscoveryResponseDto {
                workspace_id: "ws 1".to_string(),
                ..response(vec![field("title", "Title")])
            },
        ] {
            let error = ensure_bound_discovery(&bad).unwrap_err();
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(error.code, "WORKSPACE_QUERY_OWNER_UNAVAILABLE");
        }
        let many = response(
            (0..101)
                .map(|index| field(&format!("field_{index}"), "Label"))
                .collect(),
        );
        assert!(ensure_bound_discovery(&many).is_err());
    }

    #[test]
    fn validated_workspace_pins_company_and_forces_read_only() {
        let expected = CompanyId::new("c1").unwrap();
        let selected = validated_workspace(workspace("c1", true), &expected).unwrap();
        assert!(!selected.mutation);
        assert_eq!(selected.company_id, expected);
        assert_eq!(selected.branch_slug.as_deref(), Some("main"));
        let error = validated_workspace(workspace("c2", false), &expected).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "WORKSPACE_QUERY_SCOPE_REQUIRED");
    }

    #[test]
    fn transaction_exits_before_reentry() {
        use std::task::{Context, Poll, Waker};

        fn block_on<F: Future>(future: F) -> F::Output {
            let mut context = Context::from_waker(Waker::noop());
            match std::pin::pin!(future).poll(&mut context) {
                Poll::Ready(value) => value,
                Poll::Pending => panic!("fixture future must complete immediately"),
            }
        }

        let turn = Arc::new(Mutex::new(()));
        let events = Arc::new(Mutex::new(Vec::new()));
        let tx_turn = turn.clone();
        let tx_events = events.clone();
        let tx = async move {
            let guard = tx_turn.lock().unwrap();
            tx_events.lock().unwrap().push("open");
            assert!(tx_turn.try_lock().is_err());
            tx_events.lock().unwrap().push("materialized");
            drop(guard);
            tx_events.lock().unwrap().push("closed");
            Ok::<_, Error>(7)
        };
        let run_turn = turn.clone();
        let run_events = events.clone();
        let result = block_on(after_tx(tx, move |prepared| {
            let turn = run_turn.clone();
            let events = run_events.clone();
            async move {
                let guard = turn.try_lock().unwrap();
                events.lock().unwrap().push("broker");
                drop(guard);
                Ok(prepared * 2)
            }
        }));
        assert_eq!(result.unwrap(), 14);
        assert_eq!(
            events.lock().unwrap().as_slice(),
            ["open", "materialized", "closed", "broker"]
        );
    }

    struct StubOwner;

    impl OwnerQuery for StubOwner {
        fn query<'a>(
            &'a self,
            _admitted: &'a crate::workspace_query::Admitted,
        ) -> crate::workspace_query::Fut<'a, crate::workspace_query::OwnerReply> {
            Box::pin(async move { Ok(crate::workspace_query::OwnerReply::Rows(vec![])) })
        }
    }

    fn stub() -> Arc<dyn OwnerQuery> {
        Arc::new(StubOwner)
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

    #[test]
    fn per_request_broker_requires_nonempty_bound_distinct_owners() {
        let target = Target {
            app: "finance".into(),
            module: "invoices".into(),
            record_type: "invoice".into(),
        };
        let mut bindings = BTreeMap::new();
        bindings.insert(
            target.clone(),
            WorkspaceBindingKey {
                workspace_id: "ws1".into(),
                menu_id: "menu1".into(),
            },
        );
        let empty = match broker_from_owners(vec![], &bindings) {
            Ok(_) => panic!("empty owners must be denied broker construction"),
            Err(error) => error,
        };
        assert_eq!(empty.code, "WORKSPACE_QUERY_BROKER_UNAVAILABLE");
        let unbound = Target {
            app: "sales".into(),
            module: "orders".into(),
            record_type: "order".into(),
        };
        assert!(broker_from_owners(vec![(unbound, stub())], &bindings).is_err());
        assert!(
            broker_from_owners(
                vec![(target.clone(), stub()), (target.clone(), stub())],
                &bindings,
            )
            .is_err()
        );
        assert!(broker_from_owners(vec![(target, stub())], &bindings).is_ok());
    }

    #[tokio::test]
    async fn broker_source_requires_exactly_one_source() {
        let broker = Arc::new(Broker::new(BTreeMap::new()));
        assert_eq!(broker_source_count(&None, &None), 0);
        assert_eq!(broker_source_count(&Some(broker.clone()), &None), 1);
        assert_eq!(broker_source_count(&None, &Some(lazy_pool())), 1);
        assert_eq!(broker_source_count(&Some(broker), &Some(lazy_pool())), 2);
    }

    fn filtered_query(filter: &str) -> Query {
        let json = format!(
            r#"{{"target":{{"app":"finance","module":"invoices","recordType":"invoice"}},"fields":["total"],"filters":[{filter}],"limit":10,"offset":5}}"#
        );
        Query::try_from(serde_json::from_str::<WorkspaceQueryRequestDto>(&json).unwrap()).unwrap()
    }

    #[test]
    fn scope_selectors_reject_conflicts_and_preserve_pagination() {
        let denied = |query: &Query, branch: Option<&str>| {
            ensure_scope_selectors("c1", "h1", branch, Some("d1"), query).unwrap_err()
        };
        for (filter, branch) in [
            (r#"{"field":"company_id","op":"eq","values":["c2"]}"#, Some("b1")),
            (r#"{"field":"companyId","op":"in","values":["c1","c2"]}"#, Some("b1")),
            (r#"{"field":"company_id","op":"gt","values":["c1"]}"#, Some("b1")),
            (r#"{"field":"holdingId","op":"eq","values":["h2"]}"#, Some("b1")),
            (r#"{"field":"branchId","op":"eq","values":["b2"]}"#, Some("b1")),
            (r#"{"field":"branch_id","op":"in","values":["b1","b2"]}"#, Some("b1")),
            (r#"{"field":"department_id","op":"eq","values":["d2"]}"#, Some("b1")),
            (r#"{"field":"company_id","op":"eq","values":[1]}"#, Some("b1")),
            (r#"{"field":"branchId","op":"eq","values":[null]}"#, Some("b1")),
        ] {
            let error = denied(&filtered_query(filter), branch);
            assert_eq!(error.kind, FailureKind::Forbidden, "{filter}");
            assert_eq!(error.code, "WORKSPACE_QUERY_SCOPE_CONFLICT", "{filter}");
        }
        for (filter, branch) in [
            (r#"{"field":"company_id","op":"eq","values":["c1"]}"#, Some("b1")),
            (r#"{"field":"companyId","op":"in","values":["c1"]}"#, Some("b1")),
            (r#"{"field":"holding_id","op":"eq","values":["h1"]}"#, Some("b1")),
            (r#"{"field":"branchId","op":"in","values":["b1"]}"#, Some("b1")),
            (r#"{"field":"branchId","op":"in","values":["b1","b2"]}"#, None),
            (r#"{"field":"branchId","op":"eq","values":[null]}"#, None),
            (r#"{"field":"departmentId","op":"eq","values":["d1"]}"#, Some("b1")),
            (r#"{"field":"status","op":"eq","values":["c2"]}"#, Some("b1")),
        ] {
            let query = filtered_query(filter);
            assert!(
                ensure_scope_selectors("c1", "h1", branch, Some("d1"), &query).is_ok(),
                "{filter}"
            );
            assert_eq!(query.limit(), 10, "{filter}");
            assert_eq!(query.offset(), 5, "{filter}");
        }
    }

    #[test]
    fn scope_selectors_deny_invalid_values_on_unscoped_branch_and_department() {
        let denied_branch = |filter: &str| {
            ensure_scope_selectors("c1", "h1", None, Some("d1"), &filtered_query(filter))
                .unwrap_err()
        };
        for filter in [
            r#"{"field":"branchId","op":"gt","values":["b1"]}"#,
            r#"{"field":"branchId","op":"le","values":["b1"]}"#,
            r#"{"field":"branch_id","op":"eq","values":[1]}"#,
            r#"{"field":"branchId","op":"eq","values":[true]}"#,
            r#"{"field":"branchId","op":"in","values":[1,2]}"#,
            r#"{"field":"branchId","op":"eq","values":["b 1"]}"#,
            r#"{"field":"branchId","op":"eq","values":[""]}"#,
        ] {
            let error = denied_branch(filter);
            assert_eq!(error.kind, FailureKind::Forbidden, "{filter}");
            assert_eq!(error.code, "WORKSPACE_QUERY_SCOPE_CONFLICT", "{filter}");
        }
        for filter in [
            r#"{"field":"departmentId","op":"ge","values":["d1"]}"#,
            r#"{"field":"department_id","op":"eq","values":[2]}"#,
            r#"{"field":"departmentId","op":"in","values":[1]}"#,
        ] {
            let error =
                ensure_scope_selectors("c1", "h1", Some("b1"), None, &filtered_query(filter))
                    .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_QUERY_SCOPE_CONFLICT", "{filter}");
        }
        let agg = serde_json::from_str::<WorkspaceQueryRequestDto>(
            r#"{"target":{"app":"finance","module":"invoices","recordType":"invoice"},"fields":[],"filters":[{"field":"branch_id","op":"gt","values":["b1"]}],"agg":{"kind":"sum","field":"amount","groupBy":"status"},"limit":10}"#,
        )
        .unwrap();
        let agg = Query::try_from(agg).unwrap();
        let error = ensure_scope_selectors("c1", "h1", None, None, &agg).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_QUERY_SCOPE_CONFLICT");
        for (filter, branch, department) in [
            (r#"{"field":"branchId","op":"eq","values":["b2"]}"#, None, Some("d1")),
            (r#"{"field":"branchId","op":"in","values":["b1","b2"]}"#, None, Some("d1")),
            (r#"{"field":"branchId","op":"eq","values":[null]}"#, None, Some("d1")),
            (r#"{"field":"departmentId","op":"eq","values":["d2"]}"#, Some("b1"), None),
            (r#"{"field":"departmentId","op":"eq","values":[null]}"#, Some("b1"), None),
        ] {
            assert!(
                ensure_scope_selectors("c1", "h1", branch, department, &filtered_query(filter))
                    .is_ok(),
                "{filter}"
            );
        }
    }

    #[test]
    fn scope_headers_reject_conflicting_company_selectors() {
        use axum::http::HeaderName;
        fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
            let mut headers = HeaderMap::new();
            for (name, value) in pairs {
                headers.insert(
                    HeaderName::from_static(match *name {
                        "x-erpx-context-company" => "x-erpx-context-company",
                        _ => "x-erpx-requested-company",
                    }),
                    HeaderValue::try_from(*value).expect("valid test header value"),
                );
            }
            headers
        }
        let conflict = headers(&[
            ("x-erpx-context-company", "c1"),
            ("x-erpx-requested-company", "c2"),
        ]);
        let error = ensure_scope_headers(&conflict).unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(
            ensure_scope_headers(&headers(&[
                ("x-erpx-context-company", "c1"),
                ("x-erpx-requested-company", "c1"),
            ]))
            .unwrap()
            .as_deref(),
            Some("c1")
        );
        assert_eq!(
            ensure_scope_headers(&headers(&[("x-erpx-requested-company", "c2")]))
                .unwrap()
                .as_deref(),
            Some("c2")
        );
        assert_eq!(ensure_scope_headers(&headers(&[])).unwrap(), None);
        let mut duplicated = headers(&[("x-erpx-requested-company", "c1")]);
        duplicated.append(
            HeaderName::from_static("x-erpx-requested-company"),
            HeaderValue::from_static("c2"),
        );
        assert!(ensure_scope_headers(&duplicated).is_err());
    }

    #[test]
    fn conditional_cache_validators_are_rejected_before_backend() {
        assert!(reject_conditional_headers(&HeaderMap::new()).is_ok());
        for name in [
            "if-none-match",
            "if-match",
            "if-modified-since",
            "if-unmodified-since",
            "if-range",
        ] {
            for value in ["\"stale-role-a-etag\"", "*", "W/\"stale-role-a-etag\""] {
                let mut headers = HeaderMap::new();
                headers.insert(
                    HeaderName::from_static(name),
                    HeaderValue::try_from(value).expect("valid test header value"),
                );
                let error = reject_conditional_headers(&headers).unwrap_err();
                assert_eq!(error.kind, FailureKind::InvalidInput, "{name} {value}");
                assert_eq!(error.code, "WORKSPACE_QUERY_HTTP_INVALID", "{name} {value}");
            }
            let mut duplicated = HeaderMap::new();
            duplicated.insert(
                HeaderName::from_static(name),
                HeaderValue::from_static("\"a\""),
            );
            duplicated.append(
                HeaderName::from_static(name),
                HeaderValue::from_static("\"b\""),
            );
            assert!(reject_conditional_headers(&duplicated).is_err(), "{name}");
        }
        let mut mixed_case = HeaderMap::new();
        mixed_case.insert(
            HeaderName::from_bytes(b"If-None-Match").expect("valid test header name"),
            HeaderValue::from_static("\"x\""),
        );
        assert!(reject_conditional_headers(&mixed_case).is_err());
        let response = respond(Ok(WorkspaceQueryResponseDto::Rows { rows: vec![] }));
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert!(response.headers().get(header::ETAG).is_none());
        assert!(response.headers().get(header::LAST_MODIFIED).is_none());
    }

    #[test]
    fn pick_target_uses_requested_company_when_context_absent() {
        use axum::http::HeaderName;
        fn targets() -> BTreeMap<(String, String, String), &'static str> {
            BTreeMap::from([
                (
                    ("acme.example.test".into(), "acme".into(), "co-1".into()),
                    "co-1-target",
                ),
                (
                    ("acme.example.test".into(), "acme".into(), "co-2".into()),
                    "co-2-target",
                ),
            ])
        }
        fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
            let mut headers = HeaderMap::new();
            for (name, value) in pairs {
                headers.insert(
                    HeaderName::from_static(match *name {
                        "x-erpx-context-company" => "x-erpx-context-company",
                        _ => "x-erpx-requested-company",
                    }),
                    HeaderValue::try_from(*value).expect("valid test header value"),
                );
            }
            headers
        }
        let targets = targets();
        let pick = |headers: &HeaderMap| {
            pick_target(&targets, "acme.example.test", "acme", headers).copied()
        };
        assert_eq!(
            pick(&headers(&[("x-erpx-requested-company", "co-2")])),
            Ok("co-2-target")
        );
        assert_eq!(
            pick(&headers(&[
                ("x-erpx-context-company", "co-1"),
                ("x-erpx-requested-company", "co-2"),
            ])),
            Ok("co-1-target")
        );
        let missing_hint = pick(&headers(&[])).unwrap_err();
        assert_eq!(missing_hint.kind, FailureKind::Conflict);
        assert_eq!(missing_hint.code, "WORK_COMPANY_REQUIRED");
        let unknown = pick(&headers(&[("x-erpx-requested-company", "co-9")])).unwrap_err();
        assert_eq!(unknown.kind, FailureKind::Conflict);
        assert_eq!(unknown.code, "WORK_CONTEXT_CHANGED");
        let mut duplicated = headers(&[("x-erpx-requested-company", "co-1")]);
        duplicated.append(
            HeaderName::from_static("x-erpx-requested-company"),
            HeaderValue::from_static("co-2"),
        );
        assert_eq!(pick(&duplicated).unwrap_err().code, "WORK_COMPANY_REQUIRED");
        assert_eq!(
            pick_target(&targets, "northstar.example.test", "acme", &headers(&[]))
                .unwrap_err()
                .code,
            "NOT_FOUND"
        );
        let single = BTreeMap::from([(
            ("acme.example.test".into(), "acme".into(), "co-1".into()),
            "co-1-target",
        )]);
        assert_eq!(
            pick_target(
                &single,
                "acme.example.test",
                "acme",
                &headers(&[("x-erpx-requested-company", "co-9")]),
            )
            .copied(),
            Ok("co-1-target")
        );
        assert_eq!(
            pick_target(&single, "acme.example.test", "acme", &headers(&[])).copied(),
            Ok("co-1-target")
        );
    }

    #[test]
    fn deferred_target_defers_hint_errors_to_first_candidate() {
        use axum::http::HeaderName;
        fn targets() -> BTreeMap<(String, String, String), &'static str> {
            BTreeMap::from([
                (
                    ("acme.example.test".into(), "acme".into(), "co-1".into()),
                    "co-1-target",
                ),
                (
                    ("acme.example.test".into(), "acme".into(), "co-2".into()),
                    "co-2-target",
                ),
            ])
        }
        fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
            let mut headers = HeaderMap::new();
            for (name, value) in pairs {
                headers.insert(
                    HeaderName::from_static(match *name {
                        "x-erpx-context-company" => "x-erpx-context-company",
                        _ => "x-erpx-requested-company",
                    }),
                    HeaderValue::try_from(*value).expect("valid test header value"),
                );
            }
            headers
        }
        let targets = targets();
        let pick = |headers: &HeaderMap| {
            pick_target_deferred(&targets, "acme.example.test", "acme", headers)
        };
        let (target, selection) = pick(&headers(&[("x-erpx-requested-company", "co-2")])).unwrap();
        assert_eq!(*target, "co-2-target");
        assert!(selection.is_ok());
        let (target, selection) = pick(&headers(&[])).unwrap();
        assert_eq!(*target, "co-1-target");
        let error = selection.unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_COMPANY_REQUIRED");
        let (target, selection) =
            pick(&headers(&[("x-erpx-requested-company", "co-9")])).unwrap();
        assert_eq!(*target, "co-1-target");
        let error = selection.unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let (target, selection) =
            pick(&headers(&[("x-erpx-context-company", "co-9")])).unwrap();
        assert_eq!(*target, "co-1-target");
        assert_eq!(selection.unwrap_err().code, "WORK_CONTEXT_CHANGED");
        assert_eq!(
            pick_target_deferred(&targets, "northstar.example.test", "acme", &headers(&[]))
                .unwrap_err()
                .code,
            "NOT_FOUND"
        );
        assert_eq!(
            pick_target_deferred(&targets, "acme.example.test", "northstar", &headers(&[]))
                .unwrap_err()
                .code,
            "NOT_FOUND"
        );
    }

    #[test]
    fn deferred_scope_surfaces_duplicate_hint_before_company_required() {
        use axum::http::HeaderName;
        fn targets() -> BTreeMap<(String, String, String), &'static str> {
            BTreeMap::from([
                (
                    ("acme.example.test".into(), "acme".into(), "co-1".into()),
                    "co-1-target",
                ),
                (
                    ("acme.example.test".into(), "acme".into(), "co-2".into()),
                    "co-2-target",
                ),
            ])
        }
        fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
            let mut headers = HeaderMap::new();
            for (name, value) in pairs {
                headers.insert(
                    HeaderName::from_static(match *name {
                        "x-erpx-context-company" => "x-erpx-context-company",
                        _ => "x-erpx-requested-company",
                    }),
                    HeaderValue::try_from(*value).expect("valid test header value"),
                );
            }
            headers
        }
        let targets = targets();
        let mut duplicated = headers(&[("x-erpx-requested-company", "co-1")]);
        duplicated.append(
            HeaderName::from_static("x-erpx-requested-company"),
            HeaderValue::from_static("co-2"),
        );
        let (_, selection) =
            pick_target_deferred(&targets, "acme.example.test", "acme", &duplicated).unwrap();
        assert_eq!(
            selection.as_ref().unwrap_err().code,
            "WORK_COMPANY_REQUIRED"
        );
        let error =
            deferred_scope(selection, ensure_scope_headers(&duplicated), "co-1").unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "AMBIGUOUS_REQUEST_AUTHORITY");
        let missing = headers(&[]);
        let (_, selection) =
            pick_target_deferred(&targets, "acme.example.test", "acme", &missing).unwrap();
        assert_eq!(
            deferred_scope(selection, ensure_scope_headers(&missing), "co-1")
                .unwrap_err()
                .code,
            "WORK_COMPANY_REQUIRED"
        );
        let unknown = headers(&[("x-erpx-requested-company", "co-9")]);
        let (_, selection) =
            pick_target_deferred(&targets, "acme.example.test", "acme", &unknown).unwrap();
        assert_eq!(
            deferred_scope(selection, ensure_scope_headers(&unknown), "co-1")
                .unwrap_err()
                .code,
            "WORK_CONTEXT_CHANGED"
        );
        let matching = headers(&[("x-erpx-requested-company", "co-1")]);
        let (_, selection) =
            pick_target_deferred(&targets, "acme.example.test", "acme", &matching).unwrap();
        assert!(deferred_scope(selection, ensure_scope_headers(&matching), "co-1").is_ok());
        let conflict = headers(&[
            ("x-erpx-context-company", "co-1"),
            ("x-erpx-requested-company", "co-2"),
        ]);
        let (_, selection) =
            pick_target_deferred(&targets, "acme.example.test", "acme", &conflict).unwrap();
        assert_eq!(
            deferred_scope(selection, ensure_scope_headers(&conflict), "co-1")
                .unwrap_err()
                .code,
            "WORK_CONTEXT_CHANGED"
        );
    }

    #[test]
    fn typed_response_rejects_unbound_raw_fields_and_bad_cells() {
        fn query(json: &str) -> Query {
            Query::try_from(serde_json::from_str::<WorkspaceQueryRequestDto>(json).unwrap())
                .unwrap()
        }
        fn row(pairs: &[(&str, Val)], masked: &[&str]) -> Row {
            Row {
                values: pairs.iter().map(|(name, value)| (name.to_string(), value.clone())).collect(),
                masked: masked.iter().map(|name| name.to_string()).collect(),
            }
        }
        fn cell(group: Option<Val>, count: u64, value: Option<Val>) -> Cell {
            Cell { group, count, value }
        }
        fn denied(answer: &Answer, query: &Query) {
            let error = ensure_bound_answer(answer, query).unwrap_err();
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(error.code, "WORKSPACE_QUERY_OWNER_UNAVAILABLE");
        }
        let detail = query(&dto_json(""));
        let good = Answer::Rows(vec![row(
            &[("total", Val::Int(42)), ("secret", Val::Null)],
            &["secret"],
        )]);
        assert!(ensure_bound_answer(&good, &detail).is_ok());
        let dto = WorkspaceQueryResponseDto::from(match &good {
            Answer::Rows(rows) => Answer::Rows(rows.clone()),
            Answer::Cells(_) => panic!("detail answer must be rows"),
        });
        let json = serde_json::to_value(&dto).unwrap();
        assert_eq!(json["rows"][0]["values"]["total"], 42);
        assert_eq!(json["rows"][0]["values"]["secret"], serde_json::Value::Null);
        assert_eq!(json["rows"][0]["masked"][0], "secret");
        denied(
            &Answer::Rows(vec![row(
                &[("total", Val::Int(42)), ("secret", Val::Null), ("salary", Val::Int(9))],
                &["secret"],
            )]),
            &detail,
        );
        denied(
            &Answer::Rows(vec![row(&[("total", Val::Int(42))], &[])]),
            &detail,
        );
        denied(
            &Answer::Rows(vec![row(
                &[("total", Val::Int(42)), ("secret", Val::Text("leaked".into()))],
                &["secret"],
            )]),
            &detail,
        );
        denied(
            &Answer::Rows(vec![row(
                &[("total", Val::Int(42)), ("secret", Val::Null)],
                &["hidden"],
            )]),
            &detail,
        );
        let agg = query(
            r#"{"target":{"app":"finance","module":"invoices","recordType":"invoice"},"fields":[],"agg":{"kind":"sum","field":"amount","groupBy":"status"},"limit":10}"#,
        );
        let cells = |items: Vec<Cell>| {
            Answer::Cells(crate::workspace_query::Cells { items, suppressed: false })
        };
        assert!(ensure_bound_answer(
            &cells(vec![cell(Some(Val::Text("open".into())), 5, Some(Val::Int(3)))]),
            &agg,
        )
        .is_ok());
        for bad in [
            cell(None, 5, Some(Val::Int(3))),
            cell(Some(Val::Bool(true)), 5, Some(Val::Int(3))),
            cell(Some(Val::Text("open".into())), 5, Some(Val::Text("3".into()))),
            cell(Some(Val::Text("open".into())), 4, Some(Val::Int(3))),
        ] {
            denied(&cells(vec![bad]), &agg);
        }
        denied(
            &cells(vec![
                cell(Some(Val::Text("open".into())), 5, Some(Val::Int(3))),
                cell(Some(Val::Text("open".into())), 6, Some(Val::Int(4))),
            ]),
            &agg,
        );
        denied(&good, &agg);
        denied(
            &cells(vec![cell(Some(Val::Text("open".into())), 5, Some(Val::Int(3)))]),
            &detail,
        );
    }
}




