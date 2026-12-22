use crate::workspace_query::{
    Actor, ActorAuthorityPort, Agg, AggKind, Answer, Broker, Cell, FieldAuth, FieldFacts,
    Filter, Fut, MAX_TARGET_LEN, MenuAuth, MenuFacts, Op, OwnerQuery, PublishedBindingPort,
    Query, RecordAuth, RecordFacts, Row, Sort, Target, TrustedActor, Val, WorkspaceBindingKey,
    WorkspaceQueryAuthorizer,
    authority::{PgActorAuthorityPort, QUERY_DESTINATION, QUERY_READ},
};
use crate::http_scope::{BusinessScopeSlugs, selected_company_target};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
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
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind, HoldingId};
use serde::{Deserialize, Serialize};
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

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
pub enum ValDto {
    Null,
    Bool(bool),
    Int(i64),
    Text(String),
}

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

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum OpDto {
    Eq,
    Gt,
    Ge,
    Lt,
    Le,
    In,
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

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AggKindDto {
    Count,
    Sum,
    Min,
    Max,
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

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TargetDto {
    pub app: String,
    pub module: String,
    pub record_type: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FilterDto {
    pub field: String,
    pub op: OpDto,
    pub values: Vec<ValDto>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SortDto {
    pub field: String,
    pub descending: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AggDto {
    pub kind: AggKindDto,
    #[serde(default)]
    pub field: Option<String>,
    #[serde(default)]
    pub group_by: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkspaceQueryRequestDto {
    pub target: TargetDto,
    #[serde(default)]
    pub fields: Vec<String>,
    #[serde(default)]
    pub filters: Vec<FilterDto>,
    #[serde(default)]
    pub sorts: Vec<SortDto>,
    #[serde(default = "default_limit")]
    pub limit: u32,
    #[serde(default)]
    pub offset: u32,
    #[serde(default)]
    pub agg: Option<AggDto>,
}

fn default_limit() -> u32 {
    100
}

impl WorkspaceQueryRequestDto {
    pub fn into_query(self) -> Result<crate::workspace_query::Query, BusinessError> {
        crate::workspace_query::Query::new(
            Target {
                app: self.target.app,
                module: self.target.module,
                record_type: self.target.record_type,
            },
            self.fields,
            self.filters
                .into_iter()
                .map(|f| Filter {
                    field: f.field,
                    op: f.op.into(),
                    values: f.values.into_iter().map(Val::from).collect(),
                })
                .collect(),
            self.sorts
                .into_iter()
                .map(|s| Sort {
                    field: s.field,
                    descending: s.descending,
                })
                .collect(),
            self.limit,
            self.offset,
            self.agg.map(|a| Agg {
                kind: a.kind.into(),
                field: a.field,
                group_by: a.group_by,
            }),
        )
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RowDto {
    pub values: BTreeMap<String, ValDto>,
    pub masked: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CellDto {
    pub group: Option<ValDto>,
    pub count: u64,
    pub value: Option<ValDto>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum WorkspaceQueryResponseDto {
    Rows { rows: Vec<RowDto> },
    Cells { cells: Vec<CellDto>, suppressed: bool },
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

fn query_field_names(query: &Query) -> BTreeSet<String> {
    let mut names: BTreeSet<String> = query.fields().iter().cloned().collect();
    names.extend(query.filters().iter().map(|filter| filter.field.clone()));
    names.extend(query.sorts().iter().map(|sort| sort.field.clone()));
    if let Some(agg) = query.agg() {
        names.extend(agg.field.clone());
        names.extend(agg.group_by.clone());
    }
    names
}

fn ensure_same_menu(
    before: &MenuFacts,
    after: &MenuFacts,
    names: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    if !after.admitted
        || before.admitted != after.admitted
        || before.holding_id != after.holding_id
        || before.company_id != after.company_id
        || before.version != after.version
        || before.menu_version != after.menu_version
    {
        return Err(stale_scope());
    }
    if names
        .iter()
        .any(|name| before.fields.get(name.as_str()) != after.fields.get(name.as_str()))
    {
        return Err(stale_scope());
    }
    Ok(())
}

fn ensure_same_field(
    before: &FieldFacts,
    after: &FieldFacts,
    names: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    if before.effective_at != after.effective_at {
        return Err(stale_scope());
    }
    if names
        .iter()
        .any(|name| before.decisions.get(name.as_str()) != after.decisions.get(name.as_str()))
    {
        return Err(stale_scope());
    }
    Ok(())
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
        let query = dto.into_query()?;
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
                    let answer = prepared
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
                    let names = query_field_names(&prepared.query);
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
                    ensure_same_menu(&admitted_menu, &after_menu, &names)
                        .map_err(PgTransactionError::Business)?;
                    ensure_same_scope(&admitted_record, &after_record)
                        .map_err(PgTransactionError::Business)?;
                    ensure_same_field(&admitted_field, &after_field, &names)
                        .map_err(PgTransactionError::Business)?;
                    ensure_current_record(&after_record, prepared.actor.company_id())
                        .map_err(PgTransactionError::Business)?;
                    Ok(WorkspaceQueryResponseDto::from(answer))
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
        let (branch, department) = state.scopes.slugs(&headers)?.clone();
        let captured = CapturedHoldingMutation::capture(&headers, branch, department);
        let company = target.service.company_id().clone();
        let service = target.service.clone();
        service
            .read(host, inbound.into_proof(), move || {
                captured.resolve_read(company)
            }, dto)
            .await
    }
    .await;
    respond(result)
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
        let query = dto.into_query().unwrap();
        assert_eq!(query.fields(), ["total", "secret"]);
        assert_eq!(query.filters()[0].op, Op::In);
        assert_eq!(
            query.filters()[0].values,
            [Val::Text("open".into()), Val::Text("closed".into())]
        );
        assert_eq!(query.limit(), 10);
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
        assert!(dto.into_query().is_err());
        let empty_fields: WorkspaceQueryRequestDto = serde_json::from_str(
            r#"{"target":{"app":"a","module":"m","recordType":"r"},"fields":[],"limit":1}"#,
        )
        .unwrap();
        assert!(empty_fields.into_query().is_err());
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
        let names: BTreeSet<String> = ["total".into()].into_iter().collect();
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
        assert!(ensure_same_menu(&menu, &menu.clone(), &names).is_ok());
        let mut moved = menu.clone();
        moved.menu_version = 8;
        assert!(ensure_same_menu(&menu, &moved, &names).is_err());
        let mut denied = menu.clone();
        denied.admitted = false;
        assert!(ensure_same_menu(&menu, &denied, &names).is_err());
        let mut unrelated = menu.clone();
        unrelated.fields.get_mut("secret").unwrap().masked = true;
        assert!(ensure_same_menu(&menu, &unrelated, &names).is_ok());
        let mut mask = menu.clone();
        mask.fields.get_mut("total").unwrap().masked = true;
        assert!(ensure_same_menu(&menu, &mask, &names).is_err());
        let field = crate::workspace_query::FieldFacts {
            decisions: BTreeMap::from([
                ("total".into(), Decision::Share),
                ("secret".into(), Decision::Share),
            ]),
            effective_at: 42,
        };
        assert!(ensure_same_field(&field, &field.clone(), &names).is_ok());
        let mut republished = field.clone();
        republished.effective_at = 43;
        assert!(ensure_same_field(&field, &republished, &names).is_err());
        let mut unrelated_decision = field.clone();
        unrelated_decision.decisions.insert("secret".into(), Decision::Masked);
        assert!(ensure_same_field(&field, &unrelated_decision, &names).is_ok());
        let mut used_decision = field.clone();
        used_decision.decisions.insert("total".into(), Decision::Deny);
        assert!(ensure_same_field(&field, &used_decision, &names).is_err());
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
            assert!(dto.into_query().is_err(), "forged target must be rejected");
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
}




