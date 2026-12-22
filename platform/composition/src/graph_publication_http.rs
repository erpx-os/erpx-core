use crate::graph_publication::{
    GraphPublicationActor, GraphPublicationGateway, GraphPublicationScope, MAX_VERSION,
    PublishedGraph, PUBLISH_PERMISSION, READ_PERMISSION, require_actor_scope,
    require_entitled_scope, require_scope_shape,
};
use crate::http_scope::BusinessScopeSlugs;
use erpx_identity_access_server::public::{
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
    AccountPolicy, DeviceProof, RequestAudience,
};
use erpx_platform_runtime_server::public::http_support::{
    body::to_bytes,
    header,
    routing::{get, post},
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use erpx_workflow_server::public::action_eligibility::InstalledActions;
use erpx_workflow_server::public::default_workflow::{
    PgDefaultWorkflowSelectionStore, SelectionStore,
};
use erpx_workflow_server::public::graph::{GraphDocument, GraphNode, NodeKind};
use erpx_workflow_server::public::graph_action::{
    OwnerActionBinding, compile_owner_actions_for_install, owner_catalogue,
};
use erpx_workflow_server::public::graph_revision::PgGraphRevisionStore;
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use sqlx::PgConnection;
use std::{collections::BTreeMap, sync::Arc};

type Error = PgTransactionError<BusinessError>;

const DOCUMENT_BODY_LIMIT: usize = 512 * 1024 + 64 * 1024;
const CONTROL_BODY_LIMIT: usize = 4096;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_PUBLICATION_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn scope_not_entitled() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_PUBLICATION_SCOPE_NOT_ENTITLED",
        "This product workflow is not installed for your company.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_PUBLICATION_INVALID",
        "Provide a valid graph publication request.",
    )
}

fn stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_PUBLICATION_STALE",
        "This preview is based on a stale graph version. Reload the published revision and retry.",
    )
}

fn no_active() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_PUBLICATION_NO_ACTIVE",
        "There is no published graph revision to roll back from.",
    )
}

fn require_expected_version(expected: i64, current: Option<i64>) -> Result<(), BusinessError> {
    match current {
        None if expected == 0 => Ok(()),
        Some(version) if expected == version => Ok(()),
        _ => Err(stale()),
    }
}

fn require_rollback_versions(
    expected: i64,
    target: i64,
    current: Option<i64>,
) -> Result<(), BusinessError> {
    let current = current.ok_or_else(no_active)?;
    if target == current {
        return Err(invalid());
    }
    require_expected_version(expected, Some(current))
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_PUBLICATION_HTTP_UNAVAILABLE",
        "The graph publication service is unavailable.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn valid_scope_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn integer(value: Option<&Value>) -> Result<i64, BusinessError> {
    value.and_then(Value::as_i64).ok_or_else(invalid)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishBody {
    #[serde(rename = "expectedVersion")]
    expected_version: Value,
    document: GraphDocument,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishRawBody {
    #[serde(rename = "expectedVersion")]
    expected_version: Value,
    document: Box<RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RollbackBody {
    #[serde(rename = "expectedVersion")]
    expected_version: Value,
    #[serde(rename = "targetVersion")]
    target_version: Value,
}

fn publish_input(body: &[u8]) -> Result<(i64, GraphDocument), BusinessError> {
    let parsed: PublishBody = serde_json::from_slice(body).map_err(|_| invalid())?;
    let expected = integer(Some(&parsed.expected_version))?;
    if expected < 0 || expected > MAX_VERSION {
        return Err(invalid());
    }
    let raw: PublishRawBody = serde_json::from_slice(body).map_err(|_| invalid())?;
    if integer(Some(&raw.expected_version))? != expected {
        return Err(invalid());
    }
    GraphDocument::parse(raw.document.get())?;
    Ok((expected, parsed.document))
}

fn rollback_input(body: &[u8]) -> Result<(i64, i64), BusinessError> {
    let parsed: RollbackBody = serde_json::from_slice(body).map_err(|_| invalid())?;
    let expected = integer(Some(&parsed.expected_version))?;
    let target = integer(Some(&parsed.target_version))?;
    if expected < 0 || expected > MAX_VERSION || target < 1 || target > MAX_VERSION {
        return Err(invalid());
    }
    Ok((expected, target))
}

fn check_context(
    current: &AuthorizedWorkContext,
    holding: &HoldingId,
    company: &CompanyId,
    permission: &str,
) -> Result<GraphPublicationActor, BusinessError> {
    let workspace = current.selection().workspace();
    if current.holding_id() != holding || workspace.company_id != *company {
        return Err(scope());
    }
    current.require_permission(permission)?;
    Ok(GraphPublicationActor {
        user_id: current.user_id().clone(),
        company: workspace.company_id.clone(),
    })
}

fn permission(kind: Kind) -> &'static str {
    match kind {
        Kind::Current => READ_PERMISSION,
        Kind::Publish | Kind::Rollback => PUBLISH_PERMISSION,
    }
}

fn access_request(kind: Kind) -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: permission(kind).into(),
        module: None,
        destination: "workflow".into(),
        api: true,
    }
}

fn is_mutation(kind: Kind) -> bool {
    !matches!(kind, Kind::Current)
}

fn published_json(published: &PublishedGraph) -> Result<Value, BusinessError> {
    Ok(serde_json::json!({
        "product": published.product,
        "workflow": published.workflow,
        "version": published.version,
        "pointerVersion": published.pointer_version,
        "document": serde_json::to_value(&published.document).map_err(|_| unavailable())?,
    }))
}

#[derive(Clone, Copy)]
struct GraphPublicationSources(Kind);

fn lock_statement(kind: Kind) -> &'static str {
    match kind {
        Kind::Current => {
            "LOCK TABLE public.workflow_graph_revisions,public.workflow_graph_active \
             IN SHARE MODE"
        }
        Kind::Publish | Kind::Rollback => {
            "LOCK TABLE public.workflow_graph_revisions,public.workflow_graph_active \
             IN SHARE ROW EXCLUSIVE MODE"
        }
    }
}

impl HoldingWorkSourcePreparation for GraphPublicationSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            sqlx::query(lock_statement(self.0))
                .execute(&mut *connection)
                .await?;
            Ok(())
        })
    }
}

#[derive(Clone)]
pub struct GraphPublicationConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl GraphPublicationConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }
}

fn trusted_installed(
    installed: &Option<Arc<InstalledActions>>,
) -> Option<&InstalledActions> {
    installed.as_deref()
}

fn registry_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_PUBLICATION_REGISTRY_UNAVAILABLE",
        "The current workflow action registry is unavailable.",
    )
}

fn require_compiled_owner_contracts(
    document: &GraphDocument,
    installed: Option<&InstalledActions>,
) -> Result<(), BusinessError> {
    struct Declared {
        node_id: String,
        kind: NodeKind,
        operation: String,
        schema_version: u32,
        fields: Vec<String>,
        output_fields: Vec<String>,
    }
    fn declared_fields(config: &Value, key: &str) -> Result<Vec<String>, BusinessError> {
        let items = config
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(invalid)?;
        let mut fields = Vec::with_capacity(items.len());
        for item in items {
            let field = item.as_str().ok_or_else(invalid)?;
            if field.is_empty() || fields.iter().any(|seen| seen == field) {
                return Err(invalid());
            }
            fields.push(field.to_owned());
        }
        Ok(fields)
    }
    let mut declared: Vec<Declared> = Vec::new();
    for node in &document.nodes {
        if !matches!(node.kind, NodeKind::Task | NodeKind::Approval) {
            continue;
        }
        let Some(config) = &node.config else {
            continue;
        };
        let Some(operation) = config.get("operation") else {
            continue;
        };
        let operation = operation.as_str().ok_or_else(invalid)?.to_owned();
        let schema_version = config
            .get("schemaVersion")
            .and_then(Value::as_u64)
            .and_then(|version| u32::try_from(version).ok())
            .ok_or_else(invalid)?;
        declared.push(Declared {
            node_id: node.id.clone(),
            kind: node.kind,
            operation,
            schema_version,
            fields: declared_fields(config, "fields")?,
            output_fields: declared_fields(config, "outputFields")?,
        });
    }
    if declared.is_empty() {
        return Ok(());
    }
    let installed = installed.ok_or_else(registry_unavailable)?;
    let catalogue = owner_catalogue().map_err(|_| registry_unavailable())?;
    let field_refs: Vec<Vec<&str>> = declared
        .iter()
        .map(|declared| declared.fields.iter().map(String::as_str).collect())
        .collect();
    let output_refs: Vec<Vec<&str>> = declared
        .iter()
        .map(|declared| {
            declared
                .output_fields
                .iter()
                .map(String::as_str)
                .collect()
        })
        .collect();
    let bindings: Vec<OwnerActionBinding<'_>> = declared
        .iter()
        .zip(&field_refs)
        .zip(&output_refs)
        .map(|((declared, fields), output_fields)| OwnerActionBinding {
            node_id: &declared.node_id,
            operation: &declared.operation,
            record_id: &declared.node_id,
            schema_version: declared.schema_version,
            fields: fields.as_slice(),
            output_fields: output_fields.as_slice(),
        })
        .collect();
    let projected = GraphDocument {
        schema_version: document.schema_version,
        nodes: declared
            .iter()
            .map(|declared| GraphNode {
                id: declared.node_id.clone(),
                kind: declared.kind,
                label: None,
                config: None,
            })
            .collect(),
        edges: Vec::new(),
    };
    compile_owner_actions_for_install(&projected, &bindings, &catalogue, installed)
        .map_err(|error| error.business())?;
    Ok(())
}

fn require_publish_contracts(
    expected: i64,
    current: Option<i64>,
    document: &GraphDocument,
    installed: Option<&InstalledActions>,
) -> Result<(), BusinessError> {
    require_expected_version(expected, current)?;
    require_compiled_owner_contracts(document, installed)
}

const SELECTION_LOCK: &str = "SELECT workflow FROM default_workflow_selections \
 WHERE company_id=$1 AND product=$2 FOR SHARE";

fn require_entitled(
    actor: &GraphPublicationActor,
    scope: &GraphPublicationScope,
    selected: Option<&str>,
) -> Result<(), BusinessError> {
    require_actor_scope(actor, scope)?;
    require_scope_shape(scope)?;
    match selected {
        Some(workflow) => require_entitled_scope(scope, workflow),
        None => Err(scope_not_entitled()),
    }
}

async fn selected_workflow(
    connection: &mut PgConnection,
    scope: &GraphPublicationScope,
) -> Result<Option<String>, Error> {
    let _ = sqlx::query_scalar::<_, String>(SELECTION_LOCK)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .fetch_optional(&mut *connection)
        .await?;
    let mut store = PgDefaultWorkflowSelectionStore::new();
    let selection = store
        .current(&mut *connection, &scope.company, &scope.product)
        .await?;
    Ok(selection.map(|selection| selection.workflow))
}

fn publish_precheck(
    actor: &GraphPublicationActor,
    scope: &GraphPublicationScope,
    selected: Option<&str>,
    expected: i64,
    current: Option<i64>,
    document: &GraphDocument,
    installed: Option<&InstalledActions>,
) -> Result<(), BusinessError> {
    require_entitled(actor, scope, selected)?;
    require_publish_contracts(expected, current, document, installed)
}

fn rollback_precheck(
    actor: &GraphPublicationActor,
    scope: &GraphPublicationScope,
    selected: Option<&str>,
    expected: i64,
    target: i64,
    current: Option<i64>,
) -> Result<(), BusinessError> {
    require_entitled(actor, scope, selected)?;
    require_rollback_versions(expected, target, current)
}

pub struct GraphPublicationService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: GraphPublicationConfiguration,
    clock: Arc<C>,
    installed: Option<Arc<InstalledActions>>,
}

impl<C: Clock + Send + Sync + 'static> GraphPublicationService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: GraphPublicationConfiguration,
        clock: Arc<C>,
        installed: Option<Arc<InstalledActions>>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            installed,
        }
    }

    pub fn company(&self) -> &CompanyId {
        &self.configuration.company
    }

    async fn execute<Input, F>(
        &self,
        kind: Kind,
        host: &str,
        proof: DeviceProof,
        input: Input,
        action: F,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
            ) -> PgWorkFuture<'c, Value, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                access_request(kind),
                GraphPublicationSources(kind),
                action,
            )
            .await
    }

    pub async fn current<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        product: String,
        workflow: String,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        self.execute(
            Kind::Current,
            host,
            proof,
            input,
            move |connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                let product = product.clone();
                let workflow = workflow.clone();
                Box::pin(async move {
                    let actor = check_context(current, &holding, &company, READ_PERMISSION)
                        .map_err(PgTransactionError::Business)?;
                    if !valid_scope_id(&product) || !valid_scope_id(&workflow) {
                        return Err(PgTransactionError::Business(invalid()));
                    }
                    let scope = GraphPublicationScope {
                        company: actor.company.clone(),
                        product,
                        workflow,
                    };
                    let published =
                        GraphPublicationGateway::current_in(connection, &actor, &scope).await?;
                    match published {
                        Some(published) => {
                            published_json(&published).map_err(PgTransactionError::Business)
                        }
                        None => Ok(Value::Null),
                    }
                })
            },
        )
        .await
    }

    pub async fn publish<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        product: String,
        workflow: String,
        body: Arc<Vec<u8>>,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let installed = self.installed.clone();
        self.execute(
            Kind::Publish,
            host,
            proof,
            input,
            move |connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                let clock = clock.clone();
                let installed = installed.clone();
                let product = product.clone();
                let workflow = workflow.clone();
                let body = body.clone();
                Box::pin(async move {
                    let actor = check_context(current, &holding, &company, PUBLISH_PERMISSION)
                        .map_err(PgTransactionError::Business)?;
                    if !valid_scope_id(&product) || !valid_scope_id(&workflow) {
                        return Err(PgTransactionError::Business(invalid()));
                    }
                    let (expected, document) =
                        publish_input(&body).map_err(PgTransactionError::Business)?;
                    let scope = GraphPublicationScope {
                        company: actor.company.clone(),
                        product,
                        workflow,
                    };
                    let selected = selected_workflow(connection, &scope).await?;
                    let active = PgGraphRevisionStore::new()
                        .active(connection, &scope.company, &scope.product, &scope.workflow)
                        .await?;
                    publish_precheck(
                        &actor,
                        &scope,
                        selected.as_deref(),
                        expected,
                        active.as_ref().map(|pointer| pointer.version),
                        &document,
                        trusted_installed(&installed),
                    )
                    .map_err(PgTransactionError::Business)?;
                    let now = clock.now().get();
                    let published = GraphPublicationGateway::publish_in(
                        connection,
                        &actor,
                        &scope,
                        expected,
                        &document,
                        trusted_installed(&installed),
                        now,
                    )
                    .await?;
                    published_json(&published).map_err(PgTransactionError::Business)
                })
            },
        )
        .await
    }

    pub async fn rollback<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        product: String,
        workflow: String,
        body: Arc<Vec<u8>>,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let installed = self.installed.clone();
        self.execute(
            Kind::Rollback,
            host,
            proof,
            input,
            move |connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                let clock = clock.clone();
                let installed = installed.clone();
                let product = product.clone();
                let workflow = workflow.clone();
                let body = body.clone();
                Box::pin(async move {
                    let actor = check_context(current, &holding, &company, PUBLISH_PERMISSION)
                        .map_err(PgTransactionError::Business)?;
                    if !valid_scope_id(&product) || !valid_scope_id(&workflow) {
                        return Err(PgTransactionError::Business(invalid()));
                    }
                    let (expected, target) =
                        rollback_input(&body).map_err(PgTransactionError::Business)?;
                    let scope = GraphPublicationScope {
                        company: actor.company.clone(),
                        product,
                        workflow,
                    };
                    let selected = selected_workflow(connection, &scope).await?;
                    let active = PgGraphRevisionStore::new()
                        .active(connection, &scope.company, &scope.product, &scope.workflow)
                        .await?;
                    rollback_precheck(
                        &actor,
                        &scope,
                        selected.as_deref(),
                        expected,
                        target,
                        active.as_ref().map(|pointer| pointer.version),
                    )
                    .map_err(PgTransactionError::Business)?;
                    let now = clock.now().get();
                    let published = GraphPublicationGateway::rollback_in(
                        connection,
                        &actor,
                        &scope,
                        expected,
                        target,
                        trusted_installed(&installed),
                        now,
                    )
                    .await?;
                    published_json(&published).map_err(PgTransactionError::Business)
                })
            },
        )
        .await
    }
}

pub struct GraphPublicationTarget<C> {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub service: Arc<GraphPublicationService<C>>,
}

struct GraphPublicationState<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: BTreeMap<(String, String, String), GraphPublicationTarget<C>>,
}

pub fn graph_publication_router<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<GraphPublicationTarget<C>>,
) -> Result<Router, BusinessError> {
    policy.validate()?;
    let mut registered = BTreeMap::new();
    for target in targets {
        if target.host.is_empty() || target.holding_slug.is_empty() || target.origin.is_empty() {
            return Err(BusinessError::invalid(
                "GRAPH_PUBLICATION_HTTP_CONFIGURATION_INVALID",
                "Configure distinct actual Holding hosts, slugs and origins.",
            ));
        }
        let key = (
            target.host.clone(),
            target.holding_slug.clone(),
            target.service.company().as_str().to_owned(),
        );
        if registered.insert(key, target).is_some() {
            return Err(BusinessError::invalid(
                "GRAPH_PUBLICATION_HTTP_CONFIGURATION_INVALID",
                "Configure distinct actual Graph Company targets.",
            ));
        }
    }
    let current =
        "/api/v1/holdings/{holding_slug}/workflows/{product}/{workflow}/graph/publication";
    Ok(Router::new()
        .route(current, get(current_handler::<C>))
        .route(
            "/api/v1/holdings/{holding_slug}/workflows/{product}/{workflow}/graph/publication/publish",
            post(publish_handler::<C>),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/workflows/{product}/{workflow}/graph/publication/rollback",
            post(rollback_handler::<C>),
        )
        .with_state(Arc::new(GraphPublicationState {
            policy,
            scopes,
            targets: registered,
        })))
}

#[derive(Clone, Copy)]
enum Kind {
    Current,
    Publish,
    Rollback,
}

fn workspace_input(
    scopes: Arc<dyn BusinessScopeSlugs>,
    headers: HeaderMap,
    company: CompanyId,
    mutation: bool,
) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static {
    move || {
        let (branch_slug, department_slug) = scopes.slugs(&headers)?;
        let captured =
            CapturedHoldingMutation::capture(&headers, branch_slug, department_slug);
        if mutation {
            let request = captured.resolve()?;
            if request.company_id != company {
                return Err(changed());
            }
            Ok(request)
        } else {
            captured.resolve_read(company)
        }
    }
}

async fn current_handler<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<GraphPublicationState<C>>>,
    Path((slug, product, workflow)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    handle(state, slug, product, workflow, request, Kind::Current).await
}

async fn publish_handler<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<GraphPublicationState<C>>>,
    Path((slug, product, workflow)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    handle(state, slug, product, workflow, request, Kind::Publish).await
}

async fn rollback_handler<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<GraphPublicationState<C>>>,
    Path((slug, product, workflow)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    handle(state, slug, product, workflow, request, Kind::Rollback).await
}

async fn handle<C: Clock + Send + Sync + 'static>(
    state: Arc<GraphPublicationState<C>>,
    slug: String,
    product: String,
    workflow: String,
    request: Request,
    kind: Kind,
) -> Response {
    let result = async {
        let host = unique_request_header(request.headers(), "host")?.ok_or_else(not_found)?;
        let target = crate::http_scope::selected_company_target(
            &state.targets,
            host,
            &slug,
            request.headers(),
        )?;
        let mutation = is_mutation(kind);
        if mutation
            && unique_request_header(request.headers(), "origin")? != Some(target.origin.as_str())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let inbound = parse_inbound_account_request(&state.policy, request.headers())?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let host = inbound.host().to_owned();
        let proof = inbound.into_proof();
        let company = target.service.company().clone();
        let input = workspace_input(
            state.scopes.clone(),
            request.headers().clone(),
            company,
            mutation,
        );
        let service = target.service.clone();
        let data = match kind {
            Kind::Current => {
                service
                    .current(&host, proof, input, product, workflow)
                    .await
            }
            Kind::Publish => {
                let body = read_body(request, DOCUMENT_BODY_LIMIT).await?;
                service
                    .publish(&host, proof, input, product, workflow, body)
                    .await
            }
            Kind::Rollback => {
                let body = read_body(request, CONTROL_BODY_LIMIT).await?;
                service
                    .rollback(&host, proof, input, product, workflow, body)
                    .await
            }
        };
        data.map_err(business)
    }
    .await;
    let status = match kind {
        Kind::Current => StatusCode::OK,
        Kind::Publish | Kind::Rollback => StatusCode::CREATED,
    };
    match result {
        Ok(data) => private((status, Json(serde_json::json!({"data": data}))).into_response()),
        Err(error) => failure(error),
    }
}

async fn read_body(request: Request, limit: usize) -> Result<Arc<Vec<u8>>, BusinessError> {
    to_bytes(request.into_body(), limit)
        .await
        .map(|bytes| Arc::new(bytes.to_vec()))
        .map_err(|_| BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller request."))
}

fn private(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn failure(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput if error.code == "BODY_TOO_LARGE" => {
            StatusCode::PAYLOAD_TOO_LARGE
        }
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    if status == StatusCode::NOT_FOUND {
        private((status, "Not found.").into_response())
    } else {
        private(
            (
                status,
                Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
            )
                .into_response(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, UserId};

    struct FixedScopes;

    impl BusinessScopeSlugs for FixedScopes {
        fn slugs(
            &self,
            _headers: &HeaderMap,
        ) -> Result<(Option<String>, Option<String>), BusinessError> {
            Ok((Some("north".to_owned()), Some("engineering".to_owned())))
        }
    }

    fn company() -> CompanyId {
        CompanyId::new("company").unwrap()
    }

    fn stamped(
        company: Option<&str>,
        revision: Option<&str>,
        assignment: Option<&str>,
        version: Option<&str>,
    ) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", company),
            ("x-erpx-context-revision", revision),
            ("x-erpx-context-assignment", assignment),
            ("x-erpx-context-assignment-version", version),
        ] {
            if let Some(value) = value {
                headers.insert(name, HeaderValue::from_str(value).unwrap());
            }
        }
        headers
    }

    fn complete() -> HeaderMap {
        stamped(Some("company"), Some("7"), Some("grant-a"), Some("3"))
    }

    fn resolves(
        headers: HeaderMap,
        mutation: bool,
    ) -> Result<HoldingWorkspaceRequest, BusinessError> {
        workspace_input(Arc::new(FixedScopes), headers, company(), mutation)()
    }

    fn document() -> Value {
        serde_json::json!({
            "schemaVersion": 1,
            "nodes": [
                {"id": "s", "kind": "start"},
                {"id": "t", "kind": "task"},
                {"id": "e", "kind": "end"},
            ],
            "edges": [
                {"id": "e1", "from": "s", "to": "t", "kind": "next"},
                {"id": "e2", "from": "t", "to": "e", "kind": "next"},
            ],
        })
    }

    fn publish_body(expected: Value, extra: Option<(&str, Value)>) -> Vec<u8> {
        let mut value = serde_json::json!({"expectedVersion": expected, "document": document()});
        if let Some((key, claim)) = extra {
            value.as_object_mut().unwrap().insert(key.to_owned(), claim);
        }
        serde_json::to_vec(&value).unwrap()
    }

    #[test]
    fn publish_accepts_only_expected_version_and_document() {
        let (expected, document) =
            publish_input(&publish_body(serde_json::json!(0), None)).unwrap();
        assert_eq!(expected, 0);
        assert_eq!(document.nodes.len(), 3);
    }

    #[test]
    fn publish_rejects_body_identity_claims_and_extra_keys() {
        for claim in ["userId", "companyId", "holdingId", "createdBy", "createdAt"] {
            let body = publish_body(serde_json::json!(0), Some((claim, serde_json::json!("x"))));
            assert_eq!(
                publish_input(&body).unwrap_err().code,
                "GRAPH_PUBLICATION_INVALID",
                "{claim}"
            );
        }
    }

    #[test]
    fn publish_rejects_fractional_and_negative_versions() {
        for version in [
            serde_json::json!(-1),
            serde_json::json!(1.5),
            serde_json::json!("1"),
        ] {
            let body = publish_body(version.clone(), None);
            assert!(publish_input(&body).is_err(), "{version}");
        }
    }

    #[test]
    fn publish_rejects_duplicate_keys_at_envelope_document_and_node_levels() {
        let document = serde_json::to_string(&document()).unwrap();
        for body in [
            format!(r#"{{"expectedVersion":0,"expectedVersion":1,"document":{document}}}"#),
            format!(r#"{{"expectedVersion":0,"document":{document},"document":{document}}}"#),
            r#"{"expectedVersion":0,"document":{"schemaVersion":1,"schemaVersion":1,"nodes":[],"edges":[]}}"#
                .to_owned(),
            r#"{"expectedVersion":0,"document":{"schemaVersion":1,"nodes":[{"id":"s","id":"t","kind":"start"}],"edges":[]}}"#
                .to_owned(),
        ] {
            assert_eq!(
                publish_input(body.as_bytes()).unwrap_err().code,
                "GRAPH_PUBLICATION_INVALID",
                "{body}"
            );
        }
        let template = r#"{"expectedVersion":0,"document":{"schemaVersion":1,"nodes":[{"id":"s","kind":"start"},{"id":"t","kind":"task","config":__CONFIG__},{"id":"e","kind":"end"}],"edges":[{"id":"e1","from":"s","to":"t","kind":"next"},{"id":"e2","from":"t","to":"e","kind":"next"}]}}"#;
        for config in [
            r#"{"operation":"a","operation":"b"}"#,
            r#"{"outer":{"k":1,"k":2}}"#,
            r#"{"items":[{"k":1,"k":2}]}"#,
            r#"{"oper\u0061tion":"a","operation":"b"}"#,
        ] {
            let body = template.replace("__CONFIG__", config);
            assert_eq!(
                publish_input(body.as_bytes()).unwrap_err().code,
                "GRAPH_DOCUMENT_INVALID",
                "{body}"
            );
        }
        let valid = template.replace("__CONFIG__", r#"{"operation":"a","outer":{"k":1}}"#);
        assert!(publish_input(valid.as_bytes()).is_ok());
    }

    #[test]
    fn publish_rejects_escaped_duplicate_and_identity_keys() {
        let document = serde_json::to_string(&document()).unwrap();
        for body in [
            format!(r#"{{"expectedVersion":0,"expectedVersio\u006e":1,"document":{document}}}"#),
            format!(r#"{{"expectedVersion":0,"document":{document},"\u0075serId":"victim"}}"#),
        ] {
            assert_eq!(
                publish_input(body.as_bytes()).unwrap_err().code,
                "GRAPH_PUBLICATION_INVALID",
                "{body}"
            );
        }
    }

    #[test]
    fn rollback_rejects_duplicate_keys() {
        for body in [
            br#"{"expectedVersion":3,"expectedVersion":4,"targetVersion":1}"#.as_slice(),
            br#"{"expectedVersion":3,"targetVersion":1,"targetVersion":2}"#.as_slice(),
        ] {
            assert_eq!(
                rollback_input(body).unwrap_err().code,
                "GRAPH_PUBLICATION_INVALID"
            );
        }
    }

    #[test]
    fn rollback_accepts_only_integer_versions() {
        assert_eq!(
            rollback_input(br#"{"expectedVersion":3,"targetVersion":1}"#).unwrap(),
            (3, 1)
        );
        for body in [
            br#"{"expectedVersion":3,"targetVersion":0}"#.as_slice(),
            br#"{"expectedVersion":-1,"targetVersion":1}"#.as_slice(),
            br#"{"expectedVersion":3,"targetVersion":1.5}"#.as_slice(),
            br#"{"expectedVersion":3,"targetVersion":1,"companyId":"c"}"#.as_slice(),
        ] {
            assert_eq!(
                rollback_input(body).unwrap_err().code,
                "GRAPH_PUBLICATION_INVALID"
            );
        }
    }

    #[test]
    fn scope_ids_follow_the_store_bounds() {
        assert!(valid_scope_id("finance"));
        assert!(!valid_scope_id(""));
        assert!(!valid_scope_id("bad\nid"));
        assert!(!valid_scope_id(&"x".repeat(201)));
    }

    #[test]
    fn reads_lock_shared_and_writers_lock_share_row_exclusive_in_table_order() {
        for kind in [Kind::Current, Kind::Publish, Kind::Rollback] {
            let statement = lock_statement(kind);
            let revisions = statement.find("workflow_graph_revisions").unwrap();
            let active = statement.find("workflow_graph_active").unwrap();
            assert!(revisions < active, "{statement}");
            assert!(!statement.contains("NOWAIT"), "{statement}");
        }
        assert!(lock_statement(Kind::Current).ends_with("IN SHARE MODE"));
        for kind in [Kind::Publish, Kind::Rollback] {
            let statement = lock_statement(kind);
            assert!(
                statement.ends_with("IN SHARE ROW EXCLUSIVE MODE"),
                "{statement}"
            );
        }
    }

    #[test]
    fn read_uses_the_read_permission_and_mutations_use_the_publish_permission() {
        assert_eq!(permission(Kind::Current), "organization.read");
        for kind in [Kind::Publish, Kind::Rollback] {
            assert_eq!(permission(kind), "organization.manage");
        }
    }

    #[test]
    fn access_requests_carry_the_operation_permission() {
        use std::collections::BTreeSet;
        let read = BTreeSet::from(["organization.read".to_owned()]);
        let manage = BTreeSet::from(["organization.manage".to_owned()]);
        let current = access_request(Kind::Current);
        assert!(current.permission.is_satisfied_by(&read));
        assert!(!current.permission.is_satisfied_by(&manage));
        assert_eq!(current.module, None);
        assert_eq!(current.destination, "workflow");
        assert!(current.api);
        for kind in [Kind::Publish, Kind::Rollback] {
            let access = access_request(kind);
            assert!(access.permission.is_satisfied_by(&manage));
            assert!(!access.permission.is_satisfied_by(&read));
            assert_eq!(access.module, None);
            assert_eq!(access.destination, "workflow");
            assert!(access.api);
        }
    }

    #[test]
    fn mutation_captures_the_stamped_work_context() {
        let request = resolves(complete(), true).unwrap();
        assert_eq!(request.company_id, company());
        assert!(request.mutation);
        assert_eq!(request.branch_slug.as_deref(), Some("north"));
        assert_eq!(request.department_slug.as_deref(), Some("engineering"));
        let expected = request.expected.unwrap();
        assert_eq!(expected.revision, 7);
        assert_eq!(
            expected.assignment_id,
            AssignmentId::new("grant-a").unwrap()
        );
        assert_eq!(expected.assignment_version, 3);
    }

    #[test]
    fn mutation_rejects_missing_stamps_as_changed() {
        for headers in [
            stamped(None, None, None, None),
            stamped(None, Some("7"), Some("grant-a"), Some("3")),
            stamped(Some("company"), None, Some("grant-a"), Some("3")),
            stamped(Some("company"), Some("7"), None, Some("3")),
            stamped(Some("company"), Some("7"), Some("grant-a"), None),
        ] {
            let error = resolves(headers, true).unwrap_err();
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn mutation_rejects_forged_stamps_as_changed() {
        for headers in [
            stamped(Some("other-company"), Some("7"), Some("grant-a"), Some("3")),
            stamped(Some("company"), Some("seven"), Some("grant-a"), Some("3")),
            stamped(Some("company"), Some("007"), Some("grant-a"), Some("3")),
            stamped(Some("company"), Some("-1"), Some("grant-a"), Some("3")),
            stamped(
                Some("company"),
                Some("9007199254740992"),
                Some("grant-a"),
                Some("3"),
            ),
            stamped(Some("company"), Some("7"), Some(""), Some("3")),
            stamped(Some("company"), Some("7"), Some("grant-a"), Some("0")),
            stamped(Some("company"), Some("7"), Some("grant-a"), Some("three")),
        ] {
            let error = resolves(headers, true).unwrap_err();
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn mutation_rejects_duplicate_stamps_as_changed() {
        let mut headers = complete();
        headers.append(
            "x-erpx-context-revision",
            HeaderValue::from_static("7"),
        );
        let error = resolves(headers, true).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[test]
    fn read_without_stamps_stays_unstamped_and_non_mutating() {
        let request = resolves(HeaderMap::new(), false).unwrap();
        assert_eq!(request.company_id, company());
        assert!(request.expected.is_none());
        assert!(!request.mutation);
    }

    #[test]
    fn read_with_complete_stamps_carries_expected_without_mutating() {
        let request = resolves(complete(), false).unwrap();
        assert_eq!(request.company_id, company());
        assert!(request.expected.is_some());
        assert!(!request.mutation);
    }

    #[test]
    fn read_rejects_partial_stamps_as_changed() {
        for headers in [
            stamped(Some("company"), None, None, None),
            stamped(None, Some("7"), None, None),
            stamped(Some("company"), Some("7"), Some("grant-a"), None),
        ] {
            let error = resolves(headers, false).unwrap_err();
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn overwrite_stale_revisions_are_conflicts_at_the_boundary() {
        let stale_graph = BusinessError::new(
            FailureKind::Conflict,
            "GRAPH_PUBLICATION_STALE",
            "This preview is based on a stale graph version. Reload the published revision and retry.",
        );
        assert_eq!(failure(stale_graph).status(), StatusCode::CONFLICT);
        assert!(!is_mutation(Kind::Current));
        for kind in [Kind::Publish, Kind::Rollback] {
            assert!(is_mutation(kind));
            for headers in [
                stamped(None, None, None, None),
                stamped(Some("company"), None, Some("grant-a"), Some("3")),
                stamped(Some("company"), Some("seven"), Some("grant-a"), Some("3")),
                stamped(Some("company"), Some("007"), Some("grant-a"), Some("3")),
            ] {
                let error = resolves(headers, is_mutation(kind)).unwrap_err();
                assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
                assert_eq!(error.kind, FailureKind::Conflict);
                assert_eq!(failure(error).status(), StatusCode::CONFLICT);
            }
            let mut duplicate = complete();
            duplicate.append(
                "x-erpx-context-revision",
                HeaderValue::from_static("7"),
            );
            let error = resolves(duplicate, is_mutation(kind)).unwrap_err();
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
            assert_eq!(failure(error).status(), StatusCode::CONFLICT);
        }
    }

    #[test]
    fn overwrite_without_publish_permission_is_forbidden_at_the_boundary() {
        use std::collections::BTreeSet;
        let read_only = BTreeSet::from(["organization.read".to_owned()]);
        let manage = BTreeSet::from(["organization.manage".to_owned()]);
        for kind in [Kind::Publish, Kind::Rollback] {
            let access = access_request(kind);
            assert!(
                !access.permission.is_satisfied_by(&read_only),
                "{}",
                permission(kind)
            );
            assert!(!access.permission.is_satisfied_by(&BTreeSet::new()));
            assert!(access.permission.is_satisfied_by(&manage));
            let error = BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            );
            assert_eq!(failure(error).status(), StatusCode::FORBIDDEN);
        }
    }

    fn publication_boundary(
        document: &GraphDocument,
        installed: &Option<Arc<InstalledActions>>,
    ) -> Result<(), BusinessError> {
        use crate::graph_publication::require_trusted_installed_owner_actions;
        document.validate()?;
        require_compiled_owner_contracts(document, trusted_installed(installed))?;
        require_trusted_installed_owner_actions(document, trusted_installed(installed))
    }

    #[test]
    fn declared_actions_fail_closed_without_trusted_installed_actions() {
        use crate::graph_publication::require_current_owner_contracts;
        use erpx_workflow_server::public::routing_attention::FlowKind;
        let mut incomplete = document();
        incomplete["nodes"][1]["config"] = serde_json::json!({
            "operation": "finance.journal.post",
        });
        let incomplete_body = serde_json::to_vec(&serde_json::json!({
            "expectedVersion": 0,
            "document": incomplete,
        }))
        .unwrap();
        let (_, incomplete) = publish_input(&incomplete_body).unwrap();
        let error = require_current_owner_contracts(&incomplete).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let mut value = document();
        value["nodes"][1]["config"] = serde_json::json!({
            "operation": "finance.journal.post",
            "schemaVersion": 1,
            "fields": ["expectedVersion"],
            "outputFields": ["id", "status", "version"],
        });
        let body = serde_json::to_vec(&serde_json::json!({
            "expectedVersion": 0,
            "document": value,
        }))
        .unwrap();
        let (expected, declared) = publish_input(&body).unwrap();
        assert_eq!(expected, 0);
        assert_eq!(require_current_owner_contracts(&declared), Ok(()));
        let missing: Option<Arc<InstalledActions>> = None;
        let error = publication_boundary(&declared, &missing).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_REGISTRY_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let empty = Some(Arc::new(InstalledActions::default()));
        let error = publication_boundary(&declared, &empty).unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let trusted = Some(Arc::new(InstalledActions::new([(
            FlowKind::Journal,
            "post".to_owned(),
        )])));
        assert_eq!(publication_boundary(&declared, &trusted), Ok(()));
        let (rollback_expected, target) =
            rollback_input(br#"{"expectedVersion":3,"targetVersion":1}"#).unwrap();
        assert_eq!((rollback_expected, target), (3, 1));
        let error = publication_boundary(&declared, &missing).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_REGISTRY_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let error = publication_boundary(&declared, &empty).unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(publication_boundary(&declared, &trusted), Ok(()));
        let (_, plain) = publish_input(&publish_body(serde_json::json!(0), None)).unwrap();
        assert_eq!(publication_boundary(&plain, &missing), Ok(()));
    }

    #[test]
    fn missing_required_output_is_rejected_by_compile_gate() {
        use erpx_workflow_server::public::routing_attention::FlowKind;
        let trusted = Some(Arc::new(InstalledActions::new([(
            FlowKind::Journal,
            "post".to_owned(),
        )])));
        for output_fields in [
            serde_json::json!(["id", "status"]),
            serde_json::json!(["id", "version"]),
            serde_json::json!(["id"]),
        ] {
            let mut value = document();
            value["nodes"][1]["config"] = serde_json::json!({
                "operation": "finance.journal.post",
                "schemaVersion": 1,
                "fields": ["expectedVersion"],
                "outputFields": output_fields,
            });
            let body = serde_json::to_vec(&serde_json::json!({
                "expectedVersion": 0,
                "document": value,
            }))
            .unwrap();
            let (_, declared) = publish_input(&body).unwrap();
            let error = publication_boundary(&declared, &trusted).unwrap_err();
            assert_eq!(error.code, "GRAPH_ACTION_MISSING_FIELD", "{output_fields}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{output_fields}");
        }
    }

    #[test]
    fn stale_expected_version_is_a_conflict_before_cas() {
        assert_eq!(require_expected_version(0, None), Ok(()));
        assert_eq!(require_expected_version(3, Some(3)), Ok(()));
        for (expected, current) in [(0, Some(3)), (2, Some(3)), (4, Some(3)), (5, None)] {
            let error = require_expected_version(expected, current).unwrap_err();
            assert_eq!(error.code, "GRAPH_PUBLICATION_STALE", "{expected}");
            assert_eq!(error.kind, FailureKind::Conflict, "{expected}");
            assert_eq!(
                failure(error).status(),
                StatusCode::CONFLICT,
                "{expected}"
            );
        }
    }

    #[test]
    fn stale_publish_precedes_compiled_owner_contract_validation() {
        use erpx_workflow_server::public::routing_attention::FlowKind;
        let declared = |schema_version: u32| {
            let mut value = document();
            value["nodes"][1]["config"] = serde_json::json!({
                "operation": "finance.journal.post",
                "schemaVersion": schema_version,
                "fields": ["expectedVersion"],
                "outputFields": ["id", "status", "version"],
            });
            let body = serde_json::to_vec(&serde_json::json!({
                "expectedVersion": 0,
                "document": value,
            }))
            .unwrap();
            publish_input(&body).unwrap().1
        };
        let trusted = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        let changed = declared(99);
        let error = require_publish_contracts(2, Some(3), &changed, Some(&trusted)).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let valid = declared(1);
        let error = require_publish_contracts(2, Some(3), &valid, None).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = require_publish_contracts(3, Some(3), &valid, None).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_REGISTRY_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            require_publish_contracts(3, Some(3), &valid, Some(&trusted)),
            Ok(())
        );
    }

    #[test]
    fn publish_and_rollback_reject_request_provided_authority_and_impact_claims() {
        for claim in [
            "approvedImpact",
            "impactApproval",
            "impactLevel",
            "approved",
            "decision",
            "actorId",
            "permission",
            "permissions",
        ] {
            let body = publish_body(serde_json::json!(0), Some((claim, serde_json::json!(true))));
            assert_eq!(
                publish_input(&body).unwrap_err().code,
                "GRAPH_PUBLICATION_INVALID",
                "{claim}"
            );
            let rollback =
                format!(r#"{{"expectedVersion":3,"targetVersion":1,"{claim}":true}}"#);
            assert_eq!(
                rollback_input(rollback.as_bytes()).unwrap_err().code,
                "GRAPH_PUBLICATION_INVALID",
                "{claim}"
            );
        }
    }

    #[test]
    fn publish_and_rollback_reject_versions_above_the_storage_bound() {
        let body = publish_body(serde_json::json!(MAX_VERSION + 1), None);
        assert_eq!(
            publish_input(&body).unwrap_err().code,
            "GRAPH_PUBLICATION_INVALID"
        );
        for body in [
            format!(r#"{{"expectedVersion":{},"targetVersion":1}}"#, MAX_VERSION + 1),
            format!(r#"{{"expectedVersion":3,"targetVersion":{}}}"#, MAX_VERSION + 1),
        ] {
            assert_eq!(
                rollback_input(body.as_bytes()).unwrap_err().code,
                "GRAPH_PUBLICATION_INVALID",
                "{body}"
            );
        }
    }

    #[test]
    fn rollback_invalid_target_precedes_stale_expected_version() {
        let error = require_rollback_versions(2, 3, Some(3)).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(failure(error).status(), StatusCode::UNPROCESSABLE_ENTITY);
        let error = require_rollback_versions(2, 1, Some(3)).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(failure(error).status(), StatusCode::CONFLICT);
        assert_eq!(require_rollback_versions(3, 1, Some(3)), Ok(()));
        let error = require_rollback_versions(0, 1, None).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_NO_ACTIVE");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn non_entitled_actor_gets_no_stale_or_contract_outcome() {
        use erpx_workflow_server::public::routing_attention::FlowKind;
        let actor = GraphPublicationActor {
            user_id: UserId::new("user-1").unwrap(),
            company: company(),
        };
        let entitled = GraphPublicationScope {
            company: company(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
        };
        let declared = |schema_version: u32| {
            let mut value = document();
            value["nodes"][1]["config"] = serde_json::json!({
                "operation": "finance.journal.post",
                "schemaVersion": schema_version,
                "fields": ["expectedVersion"],
                "outputFields": ["id", "status", "version"],
            });
            let body = serde_json::to_vec(&serde_json::json!({
                "expectedVersion": 0,
                "document": value,
            }))
            .unwrap();
            publish_input(&body).unwrap().1
        };
        let trusted = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        for selected in [Some("other"), None] {
            let error = publish_precheck(
                &actor,
                &entitled,
                selected,
                2,
                Some(3),
                &declared(99),
                Some(&trusted),
            )
            .unwrap_err();
            assert_eq!(error.code, "GRAPH_PUBLICATION_SCOPE_NOT_ENTITLED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(failure(error).status(), StatusCode::FORBIDDEN);
            let error = publish_precheck(
                &actor,
                &entitled,
                selected,
                3,
                Some(3),
                &declared(1),
                None,
            )
            .unwrap_err();
            assert_eq!(error.code, "GRAPH_PUBLICATION_SCOPE_NOT_ENTITLED");
            let error =
                rollback_precheck(&actor, &entitled, selected, 2, 1, Some(3)).unwrap_err();
            assert_eq!(error.code, "GRAPH_PUBLICATION_SCOPE_NOT_ENTITLED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            let error =
                rollback_precheck(&actor, &entitled, selected, 0, 1, None).unwrap_err();
            assert_eq!(error.code, "GRAPH_PUBLICATION_SCOPE_NOT_ENTITLED");
        }
        let error = publish_precheck(
            &actor,
            &entitled,
            Some("approve"),
            2,
            Some(3),
            &declared(99),
            Some(&trusted),
        )
        .unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error =
            rollback_precheck(&actor, &entitled, Some("approve"), 2, 1, Some(3)).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_STALE");
        assert_eq!(
            rollback_precheck(&actor, &entitled, Some("approve"), 3, 1, Some(3)),
            Ok(())
        );
    }
}
