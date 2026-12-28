use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use erpx_workflow_server::public::action_eligibility::InstalledActions;

use erpx_workflow_server::public::default_workflow::{
    PgDefaultWorkflowSelectionStore, SelectionStore, WorkflowDefault,
};
use erpx_workflow_server::public::graph::{EdgeKind, GraphDocument, GraphNode, NodeKind};
use erpx_workflow_server::public::graph_action::{
    FieldSchema, OwnerActionBinding, compile_owner_actions_for_install, owner_action,
    owner_catalogue, owner_catalogue_for,
};
use erpx_workflow_server::public::graph_revision::ActivateArgs;
use erpx_workflow_server::public::graph_revision::{
    GraphActivePointer, GraphRevision, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_migration::{
    GraphMigrationScope, MigrationPlan, PgGraphMigrationStore, plan_migration,
};
use erpx_workflow_server::public::graph_run::CheckpointState;
use erpx_workflow_server::public::graph_template::{CapabilityRemap, import_template_installed};
use erpx_workflow_server::public::routing_attention::FlowKind;
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};
use std::collections::{HashMap, HashSet, VecDeque};

type Error = PgTransactionError<BusinessError>;

pub const PUBLISH_PERMISSION: &str = "organization.manage";
pub const READ_PERMISSION: &str = "organization.read";
pub const MAX_VERSION: i64 = 9_007_199_254_740_991;

const ACTOR_PERMISSION: &str = "SELECT id FROM assignments \
 WHERE company_id=$1 AND user_id=$2 AND revoked_at IS NULL AND scope_kind='holding' \
 AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_role_allows(role,company_id,$3) FOR SHARE";
const SELECTION_LOCK: &str = "SELECT workflow FROM default_workflow_selections \
 WHERE company_id=$1 AND product=$2 FOR SHARE";
const ACTIVE_LOCK: &str = "SELECT version FROM workflow_graph_active \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 FOR UPDATE";
const IN_FLIGHT_RUNS: &str = "SELECT run_key,output FROM workflow_graph_runs \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 \
 AND status NOT IN ('completed','failed','cancelled')";

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_PUBLICATION_FORBIDDEN",
        "Your role cannot publish or roll back graph revisions.",
    )
}

fn stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_PUBLICATION_STALE",
        "This preview is based on a stale graph version. Reload the published revision and retry.",
    )
}

fn publication_error(error: Error) -> Error {
    match error {
        PgTransactionError::Business(ref business)
            if matches!(
                business.code,
                "GRAPH_ACTIVE_STALE" | "GRAPH_REVISION_CONFLICT"
            ) =>
        {
            stale().into()
        }
        other => other,
    }
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_PUBLICATION_INVALID",
        "Provide a valid graph publication request.",
    )
}

fn no_active() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_PUBLICATION_NO_ACTIVE",
        "There is no published graph revision to roll back from.",
    )
}

fn target_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_PUBLICATION_TARGET_NOT_FOUND",
        "The graph revision to roll back to does not exist in this scope.",
    )
}

fn read_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_PUBLICATION_READ_FORBIDDEN",
        "Your role cannot read published graph revisions.",
    )
}

fn scope_not_entitled() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_PUBLICATION_SCOPE_NOT_ENTITLED",
        "This product workflow is not installed for your company.",
    )
}

fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_PUBLICATION_TRANSACTION_REQUIRED",
        "A caller transaction is required to publish graph revisions.",
    )
}

fn contract_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_PUBLICATION_CONTRACT_STALE",
        "Workflow action contracts changed since simulation. Reload the current contracts and simulate again.",
    )
}

fn registry_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_PUBLICATION_REGISTRY_UNAVAILABLE",
        "The current workflow action registry is unavailable.",
    )
}

fn action_not_installed() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FLOW_ACTION_NOT_INSTALLED",
        "This workflow action is not installed for the target kind.",
    )
}

fn subflow_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_PUBLICATION_SUBFLOW_UNAVAILABLE",
        "Subflow nodes cannot be published until the child workflow contract is verified for this company and product.",
    )
}

fn declared_fields(value: Option<&Value>) -> Result<Vec<String>, BusinessError> {
    let items = value.and_then(Value::as_array).ok_or_else(invalid)?;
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

fn require_fields_current(
    declared: &[String],
    published: &[FieldSchema],
) -> Result<(), BusinessError> {
    for field in declared {
        if !published.iter().any(|schema| schema.name() == field) {
            return Err(contract_stale());
        }
    }
    for schema in published {
        if schema.required() && !declared.iter().any(|field| field == schema.name()) {
            return Err(contract_stale());
        }
    }
    Ok(())
}

fn is_operation_key(key: &str) -> bool {
    key.trim().eq_ignore_ascii_case("operation")
}

fn operation_key_count(value: &Value) -> usize {
    let mut count = 0usize;
    let mut stack = vec![value];
    while let Some(current) = stack.pop() {
        match current {
            Value::Object(fields) => {
                for (key, item) in fields {
                    if is_operation_key(key) {
                        count += 1;
                    }
                    stack.push(item);
                }
            }
            Value::Array(items) => {
                for item in items {
                    stack.push(item);
                }
            }
            _ => {}
        }
    }
    count
}

fn is_contract_key(key: &str) -> bool {
    let key = key.trim();
    key.eq_ignore_ascii_case("schemaVersion")
        || key.eq_ignore_ascii_case("fields")
        || key.eq_ignore_ascii_case("outputFields")
}

fn require_operation_shape(document: &GraphDocument) -> Result<(), BusinessError> {
    for node in &document.nodes {
        let declared = matches!(node.kind, NodeKind::Task | NodeKind::Approval)
            && node
                .config
                .as_ref()
                .is_some_and(|config| config.get("operation").is_some());
        let expected = if declared { 1 } else { 0 };
        let count = node.config.as_ref().map(operation_key_count).unwrap_or(0);
        if count != expected {
            return Err(invalid());
        }
        if !declared
            && matches!(node.kind, NodeKind::Task | NodeKind::Approval)
            && node.config.as_ref().is_some_and(|config| {
                config
                    .as_object()
                    .is_some_and(|fields| fields.keys().any(|key| is_contract_key(key)))
            })
        {
            return Err(invalid());
        }
    }
    for edge in &document.edges {
        let count = edge.config.as_ref().map(operation_key_count).unwrap_or(0);
        if count != 0 {
            return Err(invalid());
        }
    }
    Ok(())
}

fn is_subflow_key(key: &str) -> bool {
    let key = key.trim();
    key.eq_ignore_ascii_case("workflowId")
        || key.eq_ignore_ascii_case("workflow_id")
        || key.eq_ignore_ascii_case("subflow")
}

fn subflow_key_count(value: &Value) -> usize {
    let mut count = 0usize;
    let mut stack = vec![value];
    while let Some(current) = stack.pop() {
        match current {
            Value::Object(fields) => {
                for (key, item) in fields {
                    if is_subflow_key(key) {
                        count += 1;
                    }
                    stack.push(item);
                }
            }
            Value::Array(items) => {
                for item in items {
                    stack.push(item);
                }
            }
            _ => {}
        }
    }
    count
}

fn require_subflow_closed(document: &GraphDocument) -> Result<(), BusinessError> {
    for node in &document.nodes {
        if node.kind == NodeKind::Subflow {
            return Err(subflow_unavailable());
        }
        if node
            .config
            .as_ref()
            .is_some_and(|config| subflow_key_count(config) > 0)
        {
            return Err(subflow_unavailable());
        }
    }
    for edge in &document.edges {
        if edge
            .config
            .as_ref()
            .is_some_and(|config| subflow_key_count(config) > 0)
        {
            return Err(subflow_unavailable());
        }
    }
    Ok(())
}

fn require_branch_safety(document: &GraphDocument) -> Result<(), BusinessError> {
    if document
        .nodes
        .iter()
        .all(|node| node.kind != NodeKind::Split)
    {
        return Ok(());
    }
    let mut by_id: HashMap<&str, &GraphNode> = HashMap::new();
    for node in &document.nodes {
        if by_id.insert(node.id.as_str(), node).is_some() {
            return Err(invalid());
        }
    }
    let mut split_join: HashMap<&str, &str> = HashMap::new();
    let mut join_split: HashMap<&str, &str> = HashMap::new();
    for node in &document.nodes {
        if node.kind != NodeKind::Split {
            continue;
        }
        let config = node.config.as_ref().ok_or_else(invalid)?;
        let fields = config.as_object().ok_or_else(invalid)?;
        if fields.len() != 1 {
            return Err(invalid());
        }
        let join = fields
            .get("join")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        if join.is_empty()
            || join.chars().count() > 128
            || join == node.id.as_str()
            || join.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(invalid());
        }
        let target = by_id.get(join).ok_or_else(invalid)?;
        if target.kind != NodeKind::Join {
            return Err(invalid());
        }
        if join_split.insert(join, node.id.as_str()).is_some() {
            return Err(invalid());
        }
        split_join.insert(node.id.as_str(), join);
    }
    for node in &document.nodes {
        if node.kind == NodeKind::Join && !join_split.contains_key(node.id.as_str()) {
            return Err(invalid());
        }
    }
    let mut next_out: HashMap<&str, Vec<&str>> = by_id.keys().map(|id| (*id, Vec::new())).collect();
    for edge in &document.edges {
        if !by_id.contains_key(edge.from.as_str()) || !by_id.contains_key(edge.to.as_str()) {
            return Err(invalid());
        }
        if edge.kind == EdgeKind::Next {
            next_out
                .get_mut(edge.from.as_str())
                .ok_or_else(invalid)?
                .push(edge.to.as_str());
        }
    }
    let mut owner: HashMap<&str, (&str, &str)> = HashMap::new();
    for (split, join) in &split_join {
        let split = *split;
        let join = *join;
        let heads = next_out.get(split).ok_or_else(invalid)?;
        if heads.len() < 2 {
            return Err(invalid());
        }
        let mut distinct: HashSet<&str> = HashSet::new();
        for &head in heads {
            if !distinct.insert(head) {
                return Err(invalid());
            }
        }
        for &head in heads {
            if head == join {
                continue;
            }
            let mut visited: HashSet<&str> = HashSet::new();
            let mut queue: VecDeque<&str> = VecDeque::new();
            visited.insert(head);
            queue.push_back(head);
            let mut converged = false;
            while let Some(current) = queue.pop_front() {
                if current == join {
                    converged = true;
                    continue;
                }
                let node = by_id.get(current).ok_or_else(invalid)?;
                if !matches!(
                    node.kind,
                    NodeKind::Task | NodeKind::Approval | NodeKind::Condition
                ) {
                    return Err(invalid());
                }
                if matches!(node.kind, NodeKind::Task | NodeKind::Approval)
                    && node
                        .config
                        .as_ref()
                        .is_some_and(|config| config.get("operation").is_some())
                {
                    return Err(invalid());
                }
                if let Some(next) = next_out.get(current) {
                    for &target in next {
                        if visited.insert(target) {
                            queue.push_back(target);
                        }
                    }
                }
            }
            if !converged {
                return Err(invalid());
            }
            for &member in &visited {
                if member == join {
                    continue;
                }
                if owner.insert(member, (split, head)).is_some() {
                    return Err(invalid());
                }
            }
        }
    }
    for edge in &document.edges {
        let from_owner = owner.get(edge.from.as_str()).copied();
        let to_owner = owner.get(edge.to.as_str()).copied();
        match edge.kind {
            EdgeKind::Next => {
                if let Some((split, head)) = to_owner {
                    let allowed = from_owner == Some((split, head))
                        || (edge.from.as_str() == split && edge.to.as_str() == head);
                    if !allowed {
                        return Err(invalid());
                    }
                }
                if let Some((split, head)) = from_owner {
                    let join = split_join.get(split).ok_or_else(invalid)?;
                    if edge.to.as_str() != *join && to_owner != Some((split, head)) {
                        return Err(invalid());
                    }
                }
                if by_id.get(edge.to.as_str()).map(|node| node.kind) == Some(NodeKind::Join) {
                    let split = join_split.get(edge.to.as_str()).ok_or_else(invalid)?;
                    let allowed = edge.from.as_str() == *split
                        || from_owner.map(|(owner_split, _)| owner_split) == Some(*split);
                    if !allowed {
                        return Err(invalid());
                    }
                }
            }
            EdgeKind::Back => {
                if from_owner.is_some() || to_owner.is_some() {
                    return Err(invalid());
                }
            }
        }
    }
    Ok(())
}

fn require_activation_safety(document: &GraphDocument) -> Result<(), BusinessError> {
    require_subflow_closed(document)?;
    require_operation_shape(document)?;
    require_branch_safety(document)
}

struct DeclaredAction {
    node_id: String,
    kind: NodeKind,
    operation: String,
    owner: FlowKind,
    action: String,
    schema_version: u32,
    fields: Vec<String>,
    output_fields: Vec<String>,
}

fn declared_actions(
    document: &GraphDocument,
    contracts: bool,
) -> Result<Vec<DeclaredAction>, BusinessError> {
    let mut declared = Vec::new();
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
        let operation = operation.as_str().ok_or_else(invalid)?;
        let (owner, action) = owner_action(operation, &node.id, None).ok_or_else(invalid)?;
        if !matches!(
            owner,
            FlowKind::Journal | FlowKind::Invoice | FlowKind::StockCount
        ) {
            return Err(invalid());
        }
        let (schema_version, fields, output_fields) = if contracts {
            (
                config
                    .get("schemaVersion")
                    .and_then(Value::as_u64)
                    .and_then(|version| u32::try_from(version).ok())
                    .ok_or_else(invalid)?,
                declared_fields(config.get("fields"))?,
                declared_fields(config.get("outputFields"))?,
            )
        } else {
            (0, Vec::new(), Vec::new())
        };
        declared.push(DeclaredAction {
            node_id: node.id.clone(),
            kind: node.kind,
            operation: operation.to_owned(),
            owner,
            action,
            schema_version,
            fields,
            output_fields,
        });
    }
    Ok(declared)
}

pub fn require_owner_catalogue(
    document: &GraphDocument,
    installed: Option<&InstalledActions>,
) -> Result<(), BusinessError> {
    let declared = declared_actions(document, false)?;
    if declared.is_empty() {
        return Ok(());
    }
    let installed = installed.ok_or_else(registry_unavailable)?;
    let catalogue = owner_catalogue_for(installed).map_err(|_| action_not_installed())?;
    if declared
        .iter()
        .any(|action| catalogue.get(action.owner, &action.action).is_none())
    {
        return Err(action_not_installed());
    }
    Ok(())
}

pub fn require_current_owner_contracts(document: &GraphDocument) -> Result<(), BusinessError> {
    require_activation_safety(document)?;
    let declared = declared_actions(document, true)?;
    if declared.is_empty() {
        return Ok(());
    }
    let catalogue = owner_catalogue().map_err(|_| registry_unavailable())?;
    for action in &declared {
        let published = catalogue
            .get(action.owner, &action.action)
            .ok_or_else(invalid)?;
        if action.schema_version != published.schema_version() {
            return Err(contract_stale());
        }
        require_fields_current(&action.fields, published.input())?;
        require_fields_current(&action.output_fields, published.output())?;
    }
    Ok(())
}

pub fn require_trusted_installed_owner_actions(
    document: &GraphDocument,
    installed: Option<&InstalledActions>,
) -> Result<(), BusinessError> {
    require_activation_safety(document)?;
    if declared_actions(document, false)?.is_empty() {
        return Ok(());
    }
    let installed = installed.ok_or_else(registry_unavailable)?;
    require_installed_owner_actions(document, installed)
}

pub fn require_installed_owner_actions(
    document: &GraphDocument,
    installed: &InstalledActions,
) -> Result<(), BusinessError> {
    require_activation_safety(document)?;
    for action in declared_actions(document, false)? {
        if !installed.contains(action.owner, &action.action) {
            return Err(action_not_installed());
        }
    }
    Ok(())
}

pub fn require_compiled_owner_contracts(
    document: &GraphDocument,
    installed: Option<&InstalledActions>,
) -> Result<(), BusinessError> {
    let declared = declared_actions(document, true)?;
    if declared.is_empty() {
        return Ok(());
    }
    let installed = installed.ok_or_else(registry_unavailable)?;
    let catalogue = owner_catalogue_for(installed).map_err(|_| action_not_installed())?;
    let field_refs: Vec<Vec<&str>> = declared
        .iter()
        .map(|declared| declared.fields.iter().map(String::as_str).collect())
        .collect();
    let output_refs: Vec<Vec<&str>> = declared
        .iter()
        .map(|declared| declared.output_fields.iter().map(String::as_str).collect())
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

pub fn require_publisher(granted: bool) -> Result<(), BusinessError> {
    if granted { Ok(()) } else { Err(forbidden()) }
}

pub fn require_reader(granted: bool) -> Result<(), BusinessError> {
    if granted {
        Ok(())
    } else {
        Err(read_forbidden())
    }
}

pub fn require_actor_scope(
    actor: &GraphPublicationActor,
    scope: &GraphPublicationScope,
) -> Result<(), BusinessError> {
    if actor.company == scope.company {
        Ok(())
    } else {
        Err(forbidden())
    }
}

pub fn require_scope_shape(scope: &GraphPublicationScope) -> Result<(), BusinessError> {
    WorkflowDefault::new(scope.product.as_str(), scope.workflow.as_str(), 1)
        .map_err(|_| invalid())?;
    Ok(())
}

pub fn require_entitled_scope(
    scope: &GraphPublicationScope,
    selected_workflow: &str,
) -> Result<(), BusinessError> {
    if scope.workflow == selected_workflow {
        Ok(())
    } else {
        Err(scope_not_entitled())
    }
}

pub fn plan(
    expected_version: i64,
    active: Option<&GraphActivePointer>,
) -> Result<(i64, i64), BusinessError> {
    if expected_version < 0 || expected_version > MAX_VERSION {
        return Err(invalid());
    }
    match active {
        None if expected_version == 0 => Ok((1, 0)),
        None => Err(stale()),
        Some(pointer) if expected_version == pointer.version => {
            if pointer.version >= MAX_VERSION
                || pointer.pointer_version < 1
                || pointer.pointer_version >= MAX_VERSION
            {
                Err(invalid())
            } else {
                Ok((pointer.version + 1, pointer.pointer_version))
            }
        }
        Some(_) => Err(stale()),
    }
}

pub fn plan_rollback(
    expected_version: i64,
    target_version: i64,
    active: Option<&GraphActivePointer>,
) -> Result<(i64, i64), BusinessError> {
    let Some(pointer) = active else {
        return Err(no_active());
    };
    let planned = plan(expected_version, active)?;
    if target_version < 1 || target_version > MAX_VERSION || target_version == pointer.version {
        return Err(invalid());
    }
    Ok(planned)
}

fn plan_publish(
    expected_version: i64,
    active: Option<&GraphActivePointer>,
    document: &GraphDocument,
    installed: Option<&InstalledActions>,
) -> Result<(i64, i64), BusinessError> {
    let planned = plan(expected_version, active)?;
    document.validate()?;
    require_owner_catalogue(document, installed)?;
    require_compiled_owner_contracts(document, installed)?;
    require_activation_safety(document)?;
    require_current_owner_contracts(document)?;
    require_trusted_installed_owner_actions(document, installed)?;
    Ok(planned)
}

pub fn plan_template_publish(
    expected_version: i64,
    active: Option<&GraphActivePointer>,
    template_json: &str,
    remaps: &[CapabilityRemap],
    installed: &InstalledActions,
) -> Result<(i64, i64, GraphDocument), BusinessError> {
    let catalogue = owner_catalogue().map_err(|_| registry_unavailable())?;
    let imported = import_template_installed(template_json, &catalogue, remaps, installed)?;
    let document = imported.document().clone();
    let planned = plan_publish(expected_version, active, &document, Some(installed))?;
    Ok((planned.0, planned.1, document))
}

fn plan_in_flight_migration(
    state: &CheckpointState,
    from_version: i64,
    from_document: &GraphDocument,
    to_document: &GraphDocument,
    to_version: i64,
) -> Option<MigrationPlan> {
    let from = u64::try_from(from_version).ok()?;
    let to = u64::try_from(to_version).ok()?;
    if state.pin().graph_revision() != from {
        return None;
    }
    let key = format!("mig-{from}-{to}");
    plan_migration(state, from_document, to_document, to, &key).ok()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphPublicationActor {
    pub user_id: UserId,
    pub company: CompanyId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphPublicationScope {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PublishedGraph {
    pub product: String,
    pub workflow: String,
    pub version: i64,
    pub pointer_version: i64,
    pub document: GraphDocument,
}

#[derive(Clone, Debug)]
pub(crate) struct GraphPublicationGateway;

impl GraphPublicationGateway {
    async fn permitted(
        connection: &mut PgConnection,
        actor: &GraphPublicationActor,
        scope: &GraphPublicationScope,
        permission: &str,
    ) -> Result<bool, Error> {
        let ids = sqlx::query_scalar::<_, String>(ACTOR_PERMISSION)
            .bind(scope.company.as_str())
            .bind(actor.user_id.as_str())
            .bind(permission)
            .fetch_all(&mut *connection)
            .await?;
        Ok(!ids.is_empty())
    }

    async fn require_entitled(
        connection: &mut PgConnection,
        scope: &GraphPublicationScope,
    ) -> Result<(), Error> {
        let _ = sqlx::query_scalar::<_, String>(SELECTION_LOCK)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .fetch_optional(&mut *connection)
            .await?;
        let mut store = PgDefaultWorkflowSelectionStore::new();
        let selection = store
            .current(&mut *connection, &scope.company, &scope.product)
            .await?
            .ok_or_else(scope_not_entitled)?;
        require_entitled_scope(scope, &selection.workflow)?;
        Ok(())
    }

    async fn lock_active(
        connection: &mut PgConnection,
        scope: &GraphPublicationScope,
    ) -> Result<(), Error> {
        let _ = sqlx::query_scalar::<_, i64>(ACTIVE_LOCK)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .fetch_optional(&mut *connection)
            .await?;
        Ok(())
    }

    async fn migrate_in_flight(
        connection: &mut PgConnection,
        actor: &GraphPublicationActor,
        scope: &GraphPublicationScope,
        from_version: i64,
        from_document: &GraphDocument,
        to_document: &GraphDocument,
        to_version: i64,
        now: i64,
    ) -> Result<(), Error> {
        let rows = sqlx::query(IN_FLIGHT_RUNS)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .fetch_all(&mut *connection)
            .await?;
        let mut runs: Vec<(String, Value)> = Vec::with_capacity(rows.len());
        for row in &rows {
            runs.push((row.try_get("run_key")?, row.try_get("output")?));
        }
        let store = PgGraphMigrationStore::new();
        for (run_key, output) in runs {
            let Ok(state) = CheckpointState::parse(&output.to_string()) else {
                continue;
            };
            if state.scope().tenant_id() != scope.company.as_str()
                || state.scope().run_id() != run_key
            {
                continue;
            }
            let Some(plan) = plan_in_flight_migration(
                &state,
                from_version,
                from_document,
                to_document,
                to_version,
            ) else {
                continue;
            };
            let migration_scope = GraphMigrationScope {
                company: scope.company.clone(),
                product: scope.product.clone(),
                workflow: scope.workflow.clone(),
                run_key,
            };
            match store
                .migrate(connection, &migration_scope, &plan, &actor.user_id, now)
                .await
            {
                Ok(_) => {}
                Err(PgTransactionError::Business(error))
                    if error.code.starts_with("GRAPH_MIGRATION_") => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    async fn authorize(
        connection: &mut PgConnection,
        actor: &GraphPublicationActor,
        scope: &GraphPublicationScope,
        permission: &str,
        gate: fn(bool) -> Result<(), BusinessError>,
    ) -> Result<(), Error> {
        if !connection.is_in_transaction() {
            return Err(transaction_required().into());
        }
        require_actor_scope(actor, scope)?;
        require_scope_shape(scope)?;
        gate(Self::permitted(connection, actor, scope, permission).await?)?;
        Self::require_entitled(connection, scope).await
    }

    pub(crate) async fn current_in(
        connection: &mut PgConnection,
        actor: &GraphPublicationActor,
        scope: &GraphPublicationScope,
    ) -> Result<Option<PublishedGraph>, Error> {
        Self::authorize(connection, actor, scope, READ_PERMISSION, require_reader).await?;
        let store = PgGraphRevisionStore::new();
        let Some(pointer) = store
            .active(connection, &scope.company, &scope.product, &scope.workflow)
            .await?
        else {
            return Ok(None);
        };
        let revision = store
            .revision(
                connection,
                &scope.company,
                &scope.product,
                &scope.workflow,
                pointer.version,
            )
            .await?
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "GRAPH_PUBLICATION_SOURCE_INVALID",
                    "The published graph revision is unavailable.",
                )
            })?;
        Ok(Some(PublishedGraph {
            product: pointer.product,
            workflow: pointer.workflow,
            version: pointer.version,
            pointer_version: pointer.pointer_version,
            document: revision.document,
        }))
    }

    pub(crate) async fn publish_in(
        connection: &mut PgConnection,
        actor: &GraphPublicationActor,
        scope: &GraphPublicationScope,
        expected_version: i64,
        document: &GraphDocument,
        installed: Option<&InstalledActions>,
        now: i64,
    ) -> Result<PublishedGraph, Error> {
        Self::authorize(
            connection,
            actor,
            scope,
            PUBLISH_PERMISSION,
            require_publisher,
        )
        .await?;
        if now <= 0 {
            return Err(invalid().into());
        }
        Self::lock_active(connection, scope).await?;
        let store = PgGraphRevisionStore::new();
        let active = store
            .active(connection, &scope.company, &scope.product, &scope.workflow)
            .await?;
        let (version, expected_pointer) =
            plan_publish(expected_version, active.as_ref(), document, installed)?;
        let from_version = active.as_ref().map(|pointer| pointer.version);
        let revision = GraphRevision {
            company: scope.company.clone(),
            product: scope.product.clone(),
            workflow: scope.workflow.clone(),
            version,
            document: document.clone(),
            created_by: actor.user_id.clone(),
            created_at: now,
        };
        store
            .insert_revision(connection, &revision)
            .await
            .map_err(publication_error)?;
        let pointer = store
            .activate(
                connection,
                ActivateArgs {
                    company: &scope.company,
                    product: &scope.product,
                    workflow: &scope.workflow,
                    target_version: version,
                    expected_pointer,
                    now,
                },
            )
            .await
            .map_err(publication_error)?;
        if let Some(from_version) = from_version {
            if let Some(previous) = store
                .revision(
                    connection,
                    &scope.company,
                    &scope.product,
                    &scope.workflow,
                    from_version,
                )
                .await?
            {
                Self::migrate_in_flight(
                    connection,
                    actor,
                    scope,
                    from_version,
                    &previous.document,
                    document,
                    version,
                    now,
                )
                .await?;
            }
        }
        Ok(PublishedGraph {
            product: pointer.product,
            workflow: pointer.workflow,
            version: pointer.version,
            pointer_version: pointer.pointer_version,
            document: document.clone(),
        })
    }

    pub(crate) async fn rollback_in(
        connection: &mut PgConnection,
        actor: &GraphPublicationActor,
        scope: &GraphPublicationScope,
        expected_version: i64,
        target_version: i64,
        installed: Option<&InstalledActions>,
        now: i64,
    ) -> Result<PublishedGraph, Error> {
        Self::authorize(
            connection,
            actor,
            scope,
            PUBLISH_PERMISSION,
            require_publisher,
        )
        .await?;
        if now <= 0 {
            return Err(invalid().into());
        }
        Self::lock_active(connection, scope).await?;
        let store = PgGraphRevisionStore::new();
        let active = store
            .active(connection, &scope.company, &scope.product, &scope.workflow)
            .await?;
        let (version, expected_pointer) =
            plan_rollback(expected_version, target_version, active.as_ref())?;
        let from_version = active.as_ref().map(|pointer| pointer.version);
        let target = store
            .revision(
                connection,
                &scope.company,
                &scope.product,
                &scope.workflow,
                target_version,
            )
            .await?
            .ok_or_else(target_not_found)?;
        target.document.validate()?;
        require_owner_catalogue(&target.document, installed)?;
        require_compiled_owner_contracts(&target.document, installed)?;
        require_activation_safety(&target.document)?;
        require_current_owner_contracts(&target.document)?;
        require_trusted_installed_owner_actions(&target.document, installed)?;
        let revision = GraphRevision {
            company: scope.company.clone(),
            product: scope.product.clone(),
            workflow: scope.workflow.clone(),
            version,
            document: target.document.clone(),
            created_by: actor.user_id.clone(),
            created_at: now,
        };
        store
            .insert_revision(connection, &revision)
            .await
            .map_err(publication_error)?;
        let pointer = store
            .activate(
                connection,
                ActivateArgs {
                    company: &scope.company,
                    product: &scope.product,
                    workflow: &scope.workflow,
                    target_version: version,
                    expected_pointer,
                    now,
                },
            )
            .await
            .map_err(publication_error)?;
        if let Some(from_version) = from_version {
            if let Some(previous) = store
                .revision(
                    connection,
                    &scope.company,
                    &scope.product,
                    &scope.workflow,
                    from_version,
                )
                .await?
            {
                Self::migrate_in_flight(
                    connection,
                    actor,
                    scope,
                    from_version,
                    &previous.document,
                    &target.document,
                    version,
                    now,
                )
                .await?;
            }
        }
        Ok(PublishedGraph {
            product: pointer.product,
            workflow: pointer.workflow,
            version: pointer.version,
            pointer_version: pointer.pointer_version,
            document: target.document,
        })
    }
}

#[cfg(test)]
#[path = "../../../tests/integration/workflow/rust-graph-publication-postgres.rs"]
mod publication_postgres;

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_workflow_server::public::graph::{EdgeKind, GraphEdge, GraphNode};
    use erpx_workflow_server::public::graph_run::{CheckpointScope, StepArgs};
    use serde_json::json;

    fn pointer(version: i64, pointer_version: i64) -> GraphActivePointer {
        GraphActivePointer {
            product: "finance".into(),
            workflow: "approve".into(),
            version,
            pointer_version,
            created_at: 100,
            updated_at: 100,
        }
    }

    fn actor(company: &str) -> GraphPublicationActor {
        GraphPublicationActor {
            user_id: UserId::new("user-1").unwrap(),
            company: CompanyId::new(company).unwrap(),
        }
    }

    fn scope() -> GraphPublicationScope {
        GraphPublicationScope {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
        }
    }

    #[test]
    fn first_publish_plans_version_one_without_a_pointer() {
        assert_eq!(plan(0, None).unwrap(), (1, 0));
    }

    #[test]
    fn next_publish_plans_the_following_version_and_pointer() {
        let active = pointer(3, 2);
        assert_eq!(plan(3, Some(&active)).unwrap(), (4, 2));
    }

    #[test]
    fn stale_expected_version_is_a_conflict() {
        let active = pointer(3, 2);
        for (expected, current) in [(2, Some(&active)), (4, Some(&active)), (5, None)] {
            let error = plan(expected, current).unwrap_err();
            assert_eq!(error.code, "GRAPH_PUBLICATION_STALE", "{expected}");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn negative_expected_and_overflow_versions_are_invalid() {
        let error = plan(-1, None).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let active = pointer(i64::MAX, 2);
        let error = plan(i64::MAX, Some(&active)).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID");
    }

    #[test]
    fn rollback_plans_a_new_version_from_the_target() {
        let active = pointer(3, 2);
        assert_eq!(plan_rollback(3, 1, Some(&active)).unwrap(), (4, 2));
        assert_eq!(plan_rollback(3, 2, Some(&active)).unwrap(), (4, 2));
    }

    #[test]
    fn rollback_to_the_active_version_is_invalid() {
        let active = pointer(3, 2);
        for target in [0, -1, 3] {
            let error = plan_rollback(3, target, Some(&active)).unwrap_err();
            assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID", "{target}");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }

    #[test]
    fn rollback_without_an_active_revision_is_rejected() {
        let error = plan_rollback(0, 1, None).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_NO_ACTIVE");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn rollback_with_a_stale_expected_version_is_a_conflict() {
        let active = pointer(3, 2);
        let error = plan_rollback(2, 1, Some(&active)).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[test]
    fn stale_rollback_precedes_target_validation() {
        let active = pointer(3, 2);
        for target in [0, 3, MAX_VERSION + 1] {
            let error = plan_rollback(2, target, Some(&active)).unwrap_err();
            assert_eq!(error.code, "GRAPH_PUBLICATION_STALE", "{target}");
            assert_eq!(error.kind, FailureKind::Conflict, "{target}");
        }
    }

    #[test]
    fn stale_publish_precedes_contract_validation() {
        let active = pointer(3, 2);
        let installed = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        let changed = contract_document(Some(journal_contract(
            json!(99),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        let error = plan_publish(2, Some(&active), &changed, Some(&installed)).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let valid = contract_document(Some(journal_contract(
            json!(1),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        let error = plan_publish(2, Some(&active), &valid, None).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = plan_publish(3, Some(&active), &valid, None).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_REGISTRY_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn store_stale_and_conflict_map_to_publication_stale() {
        for code in ["GRAPH_ACTIVE_STALE", "GRAPH_REVISION_CONFLICT"] {
            let error = publication_error(
                PgTransactionError::Business(BusinessError::new(
                    FailureKind::Conflict,
                    code,
                    "store error",
                )),
            );
            let PgTransactionError::Business(error) = error else {
                panic!("{code} must stay a business error");
            };
            assert_eq!(error.code, "GRAPH_PUBLICATION_STALE", "{code}");
            assert_eq!(error.kind, FailureKind::Conflict, "{code}");
        }
        let error = publication_error(PgTransactionError::Business(invalid()));
        let PgTransactionError::Business(error) = error else {
            panic!("unrelated errors must pass through");
        };
        assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID");
        let error = publication_error(PgTransactionError::Business(BusinessError::new(
            FailureKind::Conflict,
            "GRAPH_ACTIVE_INCOMPATIBLE",
            "store error",
        )));
        let PgTransactionError::Business(error) = error else {
            panic!("incompatible errors must pass through");
        };
        assert_eq!(error.code, "GRAPH_ACTIVE_INCOMPATIBLE");
    }

    #[test]
    fn publisher_gate_denies_ungranted_actors() {
        assert_eq!(require_publisher(true), Ok(()));
        let error = require_publisher(false).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn actor_company_must_match_the_graph_scope() {
        assert_eq!(require_actor_scope(&actor("company-1"), &scope()), Ok(()));
        let error = require_actor_scope(&actor("company-2"), &scope()).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn max_version_matches_the_storage_bound() {
        assert_eq!(MAX_VERSION, 9_007_199_254_740_991);
        assert_eq!(PUBLISH_PERMISSION, "organization.manage");
        assert_eq!(READ_PERMISSION, "organization.read");
    }

    #[test]
    fn plan_rejects_versions_at_or_above_the_storage_bound() {
        for active in [
            pointer(MAX_VERSION, 2),
            pointer(MAX_VERSION + 1, 2),
            pointer(1, MAX_VERSION),
            pointer(1, MAX_VERSION + 1),
            pointer(1, 0),
        ] {
            let error = plan(active.version, Some(&active)).unwrap_err();
            assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID", "{active:?}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{active:?}");
        }
        let error = plan(MAX_VERSION + 1, None).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID");
    }

    #[test]
    fn plan_accepts_the_last_reachable_version_and_pointer() {
        let active = pointer(MAX_VERSION - 1, MAX_VERSION - 1);
        assert_eq!(
            plan(MAX_VERSION - 1, Some(&active)).unwrap(),
            (MAX_VERSION, MAX_VERSION - 1)
        );
    }

    #[test]
    fn rollback_target_above_the_storage_bound_is_invalid() {
        let active = pointer(3, 2);
        let error = plan_rollback(3, MAX_VERSION + 1, Some(&active)).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(
            plan_rollback(3, MAX_VERSION, Some(&active)).unwrap(),
            (4, 2)
        );
    }

    #[test]
    fn reader_gate_denies_ungranted_actors() {
        assert_eq!(require_reader(true), Ok(()));
        let error = require_reader(false).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_READ_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn scope_shape_rejects_malformed_product_and_workflow() {
        assert_eq!(require_scope_shape(&scope()), Ok(()));
        let long = "x".repeat(201);
        for (product, workflow) in [
            ("", "approve"),
            ("finance", ""),
            ("fin\tance", "approve"),
            ("finance", "app\nrove"),
            (long.as_str(), "approve"),
            ("finance", long.as_str()),
        ] {
            let shaped = GraphPublicationScope {
                company: CompanyId::new("company-1").unwrap(),
                product: product.to_owned(),
                workflow: workflow.to_owned(),
            };
            let error = require_scope_shape(&shaped).unwrap_err();
            assert_eq!(
                error.code, "GRAPH_PUBLICATION_INVALID",
                "{product:?} {workflow:?}"
            );
            assert_eq!(
                error.kind,
                FailureKind::InvalidInput,
                "{product:?} {workflow:?}"
            );
        }
    }

    #[test]
    fn entitled_scope_must_match_the_installed_selection() {
        assert_eq!(require_entitled_scope(&scope(), "approve"), Ok(()));
        for selected in ["custom", "", "APPROVE"] {
            let error = require_entitled_scope(&scope(), selected).unwrap_err();
            assert_eq!(
                error.code, "GRAPH_PUBLICATION_SCOPE_NOT_ENTITLED",
                "{selected}"
            );
            assert_eq!(error.kind, FailureKind::Forbidden, "{selected}");
        }
    }

    fn contract_node(id: &str, kind: NodeKind, config: Option<Value>) -> GraphNode {
        GraphNode {
            id: id.into(),
            kind,
            label: None,
            config,
        }
    }

    fn contract_edge(id: &str, from: &str, to: &str) -> GraphEdge {
        GraphEdge {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            kind: EdgeKind::Next,
            label: None,
            config: None,
        }
    }

    fn contract_document(config: Option<Value>) -> GraphDocument {
        GraphDocument::new(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node("t", NodeKind::Task, config),
                contract_node("e", NodeKind::End, None),
            ],
            vec![contract_edge("e1", "s", "t"), contract_edge("e2", "t", "e")],
        )
        .unwrap()
    }

    fn journal_contract(schema_version: Value, fields: Value, output_fields: Value) -> Value {
        json!({
            "operation": "finance.journal.post",
            "schemaVersion": schema_version,
            "fields": fields,
            "outputFields": output_fields,
        })
    }

    #[test]
    fn current_journal_contract_passes_at_publish() {
        let document = contract_document(Some(journal_contract(
            json!(1),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        assert_eq!(require_current_owner_contracts(&document), Ok(()));
    }

    #[test]
    fn current_invoice_settle_contract_passes_at_publish() {
        let document = contract_document(Some(json!({
            "operation": "commerce.invoice.settle",
            "schemaVersion": 1,
            "fields": ["expectedVersion", "date", "amount", "reference"],
            "outputFields": ["id", "outstandingMinor", "paymentId"],
        })));
        assert_eq!(require_current_owner_contracts(&document), Ok(()));
    }

    #[test]
    fn contract_changed_since_simulation_is_rejected() {
        for (schema_version, fields, output_fields) in [
            (
                json!(99),
                json!(["expectedVersion"]),
                json!(["id", "status", "version"]),
            ),
            (
                json!(1),
                json!(["expectedVersion", "removedField"]),
                json!(["id", "status", "version"]),
            ),
            (json!(1), json!([]), json!(["id", "status", "version"])),
            (json!(1), json!(["expectedVersion"]), json!([])),
        ] {
            let document = contract_document(Some(journal_contract(
                schema_version,
                fields,
                output_fields,
            )));
            let error = require_current_owner_contracts(&document).unwrap_err();
            assert_eq!(error.code, "GRAPH_PUBLICATION_CONTRACT_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn unknown_or_malformed_owner_contracts_are_invalid() {
        for config in [
            json!({
                "operation": "finance.journal.unknown",
                "schemaVersion": 1,
                "fields": ["expectedVersion"],
                "outputFields": ["id"],
            }),
            json!({
                "operation": "expense.submit",
                "schemaVersion": 1,
                "fields": ["amount"],
                "outputFields": ["id"],
            }),
            json!({
                "operation": "finance.journal.post",
                "schemaVersion": "1",
                "fields": ["expectedVersion"],
                "outputFields": ["id", "status", "version"],
            }),
            json!({
                "operation": "finance.journal.post",
                "schemaVersion": 1,
                "fields": "expectedVersion",
                "outputFields": ["id", "status", "version"],
            }),
            json!({
                "operation": "finance.journal.post",
                "schemaVersion": 1,
                "fields": ["expectedVersion", "expectedVersion"],
                "outputFields": ["id", "status", "version"],
            }),
        ] {
            let document = contract_document(Some(config.clone()));
            let error = require_current_owner_contracts(&document).unwrap_err();
            assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID", "{config}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{config}");
        }
    }

    #[test]
    fn tasks_without_a_declared_contract_keep_the_existing_publish_shape() {
        for config in [None, Some(json!({ "label": "review" }))] {
            let document = contract_document(config);
            assert_eq!(require_current_owner_contracts(&document), Ok(()));
        }
    }

    #[test]
    fn approval_nodes_with_declared_contracts_are_checked() {
        let document = GraphDocument::new(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node(
                    "a",
                    NodeKind::Approval,
                    Some(journal_contract(
                        json!(99),
                        json!(["expectedVersion"]),
                        json!(["id", "status", "version"]),
                    )),
                ),
                contract_node("e", NodeKind::End, None),
            ],
            vec![contract_edge("e1", "s", "a"), contract_edge("e2", "a", "e")],
        )
        .unwrap();
        let error = require_current_owner_contracts(&document).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_CONTRACT_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[test]
    fn previously_authorized_uninstalled_action_is_rejected_at_activation() {
        let settle = contract_document(Some(json!({
            "operation": "commerce.invoice.settle",
            "schemaVersion": 1,
            "fields": ["expectedVersion", "date", "amount", "reference"],
            "outputFields": ["id", "outstandingMinor", "paymentId"],
        })));
        assert_eq!(require_current_owner_contracts(&settle), Ok(()));
        let journal_only = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        for installed in [InstalledActions::default(), journal_only] {
            let error = require_installed_owner_actions(&settle, &installed).unwrap_err();
            assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
        let trusted = InstalledActions::new([
            (FlowKind::Journal, "post".to_owned()),
            (FlowKind::Invoice, "settle".to_owned()),
        ]);
        assert_eq!(
            require_trusted_installed_owner_actions(&settle, Some(&trusted)),
            Ok(())
        );
        let journal = contract_document(Some(journal_contract(
            json!(1),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        let error =
            require_installed_owner_actions(&journal, &InstalledActions::default()).unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            require_trusted_installed_owner_actions(&journal, Some(&trusted)),
            Ok(())
        );
    }

    #[test]
    fn uninstalled_owner_action_is_rejected_at_activation() {
        let settle = contract_document(Some(json!({
            "operation": "commerce.invoice.settle",
            "schemaVersion": 1,
            "fields": ["expectedVersion", "date", "amount", "reference"],
            "outputFields": ["id", "outstandingMinor", "paymentId"],
        })));
        assert_eq!(require_current_owner_contracts(&settle), Ok(()));
        let journal_only = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        let error =
            require_trusted_installed_owner_actions(&settle, Some(&journal_only)).unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let journal = contract_document(Some(journal_contract(
            json!(1),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        assert_eq!(require_current_owner_contracts(&journal), Ok(()));
        let error =
            require_trusted_installed_owner_actions(&journal, Some(&InstalledActions::default()))
                .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn missing_trusted_installed_actions_fails_closed() {
        let journal = contract_document(Some(journal_contract(
            json!(1),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        assert_eq!(require_current_owner_contracts(&journal), Ok(()));
        let error = require_trusted_installed_owner_actions(&journal, None).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_REGISTRY_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        for config in [None, Some(json!({ "label": "review" }))] {
            assert_eq!(
                require_trusted_installed_owner_actions(&contract_document(config), None),
                Ok(())
            );
        }
    }

    #[test]
    fn owner_catalogue_gate_uses_installed_discovery_and_fails_closed() {
        let journal = contract_document(Some(journal_contract(
            json!(1),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        let settle = contract_document(Some(json!({
            "operation": "commerce.invoice.settle",
            "schemaVersion": 1,
            "fields": ["expectedVersion", "date", "amount", "reference"],
            "outputFields": ["id", "outstandingMinor", "paymentId"],
        })));
        let journal_only = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        let bogus = InstalledActions::new([(FlowKind::Journal, "unknown".to_owned())]);
        assert_eq!(require_owner_catalogue(&journal, Some(&journal_only)), Ok(()));
        for installed in [InstalledActions::default(), bogus] {
            let error = require_owner_catalogue(&journal, Some(&installed)).unwrap_err();
            assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
        let error = require_owner_catalogue(&journal, None).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_REGISTRY_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let error = require_owner_catalogue(&settle, Some(&journal_only)).unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let journal_post = contract_document(Some(json!({
            "operation": "finance.journal.post",
            "schemaVersion": 1,
            "fields": ["expectedVersion"],
            "outputFields": ["id", "status", "version"],
        })));
        let claimed = InstalledActions::new([(FlowKind::Journal, "unknown".to_owned())]);
        let error = require_owner_catalogue(&journal_post, Some(&claimed)).unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        for config in [None, Some(json!({ "label": "review" }))] {
            assert_eq!(
                require_owner_catalogue(&contract_document(config), None),
                Ok(())
            );
        }
        let expense = contract_document(Some(json!({
            "operation": "expense.submit",
            "schemaVersion": 1,
            "fields": ["amount"],
            "outputFields": ["id"],
        })));
        let error = require_owner_catalogue(&expense, Some(&journal_only)).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let error = plan_publish(0, None, &settle, Some(&journal_only)).unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn rollback_missing_required_output_is_rejected_by_compile_gate() {
        let trusted = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        for output_fields in [
            json!(["id", "status"]),
            json!(["id", "version"]),
            json!(["id"]),
        ] {
            let document = contract_document(Some(journal_contract(
                json!(1),
                json!(["expectedVersion"]),
                output_fields.clone(),
            )));
            let error = require_compiled_owner_contracts(&document, Some(&trusted)).unwrap_err();
            assert_eq!(error.code, "GRAPH_ACTION_MISSING_FIELD", "{output_fields}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{output_fields}");
        }
        let complete = contract_document(Some(journal_contract(
            json!(1),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        assert_eq!(
            require_compiled_owner_contracts(&complete, Some(&trusted)),
            Ok(())
        );
        let error = require_compiled_owner_contracts(&complete, None).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_REGISTRY_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn publish_missing_required_output_is_rejected_for_every_owner() {
        let active = pointer(3, 2);
        let installed = InstalledActions::new([
            (FlowKind::Journal, "post".to_owned()),
            (FlowKind::Invoice, "post".to_owned()),
            (FlowKind::Invoice, "settle".to_owned()),
        ]);
        for (operation, fields, outputs) in [
            (
                "finance.journal.post",
                json!(["expectedVersion"]),
                json!(["id", "status"]),
            ),
            (
                "finance.invoice.post",
                json!(["periodId", "entryDate"]),
                json!(["id", "journalId"]),
            ),
            (
                "commerce.invoice.settle",
                json!(["expectedVersion", "date", "amount", "reference"]),
                json!(["id", "outstandingMinor"]),
            ),
        ] {
            let document = contract_document(Some(json!({
                "operation": operation,
                "schemaVersion": 1,
                "fields": fields,
                "outputFields": outputs,
            })));
            let error =
                plan_publish(3, Some(&active), &document, Some(&installed)).unwrap_err();
            assert_eq!(error.code, "GRAPH_ACTION_MISSING_FIELD", "{operation} {outputs}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{operation} {outputs}");
            let error = require_current_owner_contracts(&document).unwrap_err();
            assert_eq!(
                error.code, "GRAPH_PUBLICATION_CONTRACT_STALE",
                "{operation} {outputs}"
            );
            assert_eq!(error.kind, FailureKind::Conflict, "{operation} {outputs}");
        }
        let complete = contract_document(Some(journal_contract(
            json!(1),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        assert_eq!(require_current_owner_contracts(&complete), Ok(()));
        assert_eq!(
            plan_publish(3, Some(&active), &complete, Some(&installed)),
            Ok((4, 2))
        );
    }

    #[test]
    fn compiled_gate_binds_the_installed_catalogue() {
        let journal_only = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        let settle = contract_document(Some(json!({
            "operation": "commerce.invoice.settle",
            "schemaVersion": 1,
            "fields": ["expectedVersion", "date", "amount", "reference"],
            "outputFields": ["id", "outstandingMinor", "paymentId"],
        })));
        let error = require_compiled_owner_contracts(&settle, Some(&journal_only)).unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let journal = contract_document(Some(journal_contract(
            json!(1),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        let bogus = InstalledActions::new([(FlowKind::Journal, "unknown".to_owned())]);
        let error = require_compiled_owner_contracts(&journal, Some(&bogus)).unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            require_compiled_owner_contracts(&journal, Some(&journal_only)),
            Ok(())
        );
        let stale = contract_document(Some(journal_contract(
            json!(99),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        let error = require_compiled_owner_contracts(&stale, Some(&journal_only)).unwrap_err();
        assert_eq!(error.code, "GRAPH_ACTION_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let expense = contract_document(Some(json!({
            "operation": "expense.submit",
            "schemaVersion": 1,
            "fields": ["amount"],
            "outputFields": ["id"],
        })));
        let error = require_compiled_owner_contracts(&expense, Some(&journal_only)).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn installed_gate_keeps_undeclared_and_non_owner_shapes() {
        let installed = InstalledActions::default();
        for config in [None, Some(json!({ "label": "review" }))] {
            assert_eq!(
                require_installed_owner_actions(&contract_document(config), &installed),
                Ok(())
            );
        }
        let expense = contract_document(Some(json!({
            "operation": "expense.submit",
            "schemaVersion": 1,
            "fields": ["amount"],
            "outputFields": ["id"],
        })));
        let error = require_installed_owner_actions(&expense, &installed).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    fn branch_document(
        a_kind: NodeKind,
        a_config: Option<Value>,
        b_kind: NodeKind,
        b_config: Option<Value>,
    ) -> GraphDocument {
        GraphDocument::new(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node("sp", NodeKind::Split, Some(json!({ "join": "j" }))),
                contract_node("a", a_kind, a_config),
                contract_node("b", b_kind, b_config),
                contract_node("j", NodeKind::Join, None),
                contract_node("e", NodeKind::End, None),
            ],
            vec![
                contract_edge("e1", "s", "sp"),
                contract_edge("e2", "sp", "a"),
                contract_edge("e3", "sp", "b"),
                contract_edge("e4", "a", "j"),
                contract_edge("e5", "b", "j"),
                contract_edge("e6", "j", "e"),
            ],
        )
        .unwrap()
    }

    fn raw_document(nodes: Vec<GraphNode>, edges: Vec<GraphEdge>) -> GraphDocument {
        GraphDocument {
            schema_version: 1,
            nodes,
            edges,
        }
    }

    fn assert_activation_invalid(document: &GraphDocument) {
        let installed = InstalledActions::new([
            (FlowKind::Journal, "post".to_owned()),
            (FlowKind::Invoice, "settle".to_owned()),
        ]);
        for error in [
            require_current_owner_contracts(document).unwrap_err(),
            require_installed_owner_actions(document, &installed).unwrap_err(),
            require_trusted_installed_owner_actions(document, Some(&installed)).unwrap_err(),
            require_trusted_installed_owner_actions(document, None).unwrap_err(),
        ] {
            assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }

    #[test]
    fn parallel_branches_without_side_effects_keep_publishing() {
        let document = branch_document(
            NodeKind::Task,
            None,
            NodeKind::Task,
            Some(json!({ "label": "review" })),
        );
        assert_eq!(require_current_owner_contracts(&document), Ok(()));
        assert_eq!(
            require_installed_owner_actions(&document, &InstalledActions::default()),
            Ok(())
        );
        assert_eq!(
            require_trusted_installed_owner_actions(&document, None),
            Ok(())
        );
        let conditioned = GraphDocument::new(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node("sp", NodeKind::Split, Some(json!({ "join": "j" }))),
                contract_node(
                    "c",
                    NodeKind::Condition,
                    Some(json!({ "conditionId": "route-1" })),
                ),
                contract_node("a", NodeKind::Task, None),
                contract_node("b", NodeKind::Task, None),
                contract_node("h", NodeKind::Task, None),
                contract_node("j", NodeKind::Join, None),
                contract_node("e", NodeKind::End, None),
            ],
            vec![
                contract_edge("e1", "s", "sp"),
                contract_edge("e2", "sp", "c"),
                contract_edge("e3", "sp", "h"),
                contract_edge("e4", "c", "a"),
                contract_edge("e5", "c", "b"),
                contract_edge("e6", "a", "j"),
                contract_edge("e7", "b", "j"),
                contract_edge("e8", "h", "j"),
                contract_edge("e9", "j", "e"),
            ],
        )
        .unwrap();
        assert_eq!(require_current_owner_contracts(&conditioned), Ok(()));
        assert_eq!(require_activation_safety(&conditioned), Ok(()));
    }

    #[test]
    fn parallel_branch_side_effect_operation_is_rejected() {
        let journal = journal_contract(
            json!(1),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        );
        let settle = json!({
            "operation": "commerce.invoice.settle",
            "schemaVersion": 1,
            "fields": ["expectedVersion", "date", "amount", "reference"],
            "outputFields": ["id", "outstandingMinor", "paymentId"],
        });
        for document in [
            branch_document(NodeKind::Task, Some(journal.clone()), NodeKind::Task, None),
            branch_document(NodeKind::Task, None, NodeKind::Task, Some(journal.clone())),
            branch_document(
                NodeKind::Approval,
                Some(journal.clone()),
                NodeKind::Task,
                None,
            ),
            branch_document(NodeKind::Task, None, NodeKind::Task, Some(settle)),
        ] {
            assert_activation_invalid(&document);
        }
    }

    #[test]
    fn operation_on_non_task_nodes_is_rejected() {
        let conditioned = GraphDocument::new(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node(
                    "c",
                    NodeKind::Condition,
                    Some(json!({ "operation": "finance.journal.post" })),
                ),
                contract_node("t", NodeKind::Task, None),
                contract_node("e", NodeKind::End, None),
            ],
            vec![
                contract_edge("e1", "s", "c"),
                contract_edge("e2", "c", "t"),
                contract_edge("e3", "c", "e"),
                contract_edge("e4", "t", "e"),
            ],
        )
        .unwrap();
        assert_activation_invalid(&conditioned);
        let mut retry = contract_edge("e3", "t", "l");
        retry.kind = EdgeKind::Back;
        let looped = GraphDocument::new(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node(
                    "c",
                    NodeKind::Condition,
                    Some(json!({ "conditionId": "route-1" })),
                ),
                contract_node("t", NodeKind::Task, None),
                contract_node(
                    "l",
                    NodeKind::Loop,
                    Some(json!({
                        "maxIterations": 2,
                        "operation": "finance.journal.post",
                    })),
                ),
                contract_node("e", NodeKind::End, None),
            ],
            vec![
                contract_edge("e1", "s", "c"),
                contract_edge("e2", "c", "t"),
                retry,
                contract_edge("e4", "c", "l"),
                contract_edge("e5", "l", "e"),
            ],
        )
        .unwrap();
        assert_activation_invalid(&looped);
        let split_operation = raw_document(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node(
                    "sp",
                    NodeKind::Split,
                    Some(json!({
                        "join": "j",
                        "operation": "finance.journal.post",
                    })),
                ),
                contract_node("a", NodeKind::Task, None),
                contract_node("b", NodeKind::Task, None),
                contract_node("j", NodeKind::Join, None),
                contract_node("e", NodeKind::End, None),
            ],
            vec![
                contract_edge("e1", "s", "sp"),
                contract_edge("e2", "sp", "a"),
                contract_edge("e3", "sp", "b"),
                contract_edge("e4", "a", "j"),
                contract_edge("e5", "b", "j"),
                contract_edge("e6", "j", "e"),
            ],
        );
        assert_activation_invalid(&split_operation);
        let start_operation = raw_document(
            vec![
                contract_node(
                    "s",
                    NodeKind::Start,
                    Some(json!({ "operation": "finance.journal.post" })),
                ),
                contract_node("t", NodeKind::Task, None),
                contract_node("e", NodeKind::End, None),
            ],
            vec![contract_edge("e1", "s", "t"), contract_edge("e2", "t", "e")],
        );
        assert_activation_invalid(&start_operation);
    }

    #[test]
    fn nested_operation_config_is_rejected() {
        let mut stepped = journal_contract(
            json!(1),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        );
        stepped["steps"] = json!([{ "operation": "finance.journal.post" }]);
        for config in [
            json!({ "steps": [{ "operation": "finance.journal.post" }] }),
            json!({ "options": { "retry": { "operation": "finance.journal.post" } } }),
            json!({ "Operation": "finance.journal.post" }),
            stepped,
        ] {
            let document = contract_document(Some(config));
            assert_activation_invalid(&document);
        }
        let mut edge_operation = contract_document(None);
        edge_operation.edges[0].config = Some(json!({ "operation": "finance.journal.post" }));
        assert_activation_invalid(&edge_operation);
        let mut edge_stepped = contract_document(None);
        edge_stepped.edges[0].config =
            Some(json!({ "steps": [{ "operation": "finance.journal.post" }] }));
        assert_activation_invalid(&edge_stepped);
    }

    #[test]
    fn invalid_parallel_paths_fail_closed() {
        let missing_join = raw_document(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node("sp", NodeKind::Split, Some(json!({ "join": "ghost" }))),
                contract_node("a", NodeKind::Task, None),
                contract_node("b", NodeKind::Task, None),
                contract_node("e", NodeKind::End, None),
            ],
            vec![
                contract_edge("e1", "s", "sp"),
                contract_edge("e2", "sp", "a"),
                contract_edge("e3", "sp", "b"),
                contract_edge("e4", "a", "e"),
                contract_edge("e5", "b", "e"),
            ],
        );
        assert_activation_invalid(&missing_join);
        let loop_branch = raw_document(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node("sp", NodeKind::Split, Some(json!({ "join": "j" }))),
                contract_node("l", NodeKind::Loop, Some(json!({ "maxIterations": 2 }))),
                contract_node("b", NodeKind::Task, None),
                contract_node("j", NodeKind::Join, None),
                contract_node("e", NodeKind::End, None),
            ],
            vec![
                contract_edge("e1", "s", "sp"),
                contract_edge("e2", "sp", "l"),
                contract_edge("e3", "sp", "b"),
                contract_edge("e4", "l", "j"),
                contract_edge("e5", "b", "j"),
                contract_edge("e6", "j", "e"),
            ],
        );
        assert_activation_invalid(&loop_branch);
        let nonconverging = raw_document(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node("sp", NodeKind::Split, Some(json!({ "join": "j" }))),
                contract_node("a", NodeKind::Task, None),
                contract_node("b", NodeKind::Task, None),
                contract_node("j", NodeKind::Join, None),
                contract_node("e", NodeKind::End, None),
            ],
            vec![
                contract_edge("e1", "s", "sp"),
                contract_edge("e2", "sp", "a"),
                contract_edge("e3", "sp", "b"),
                contract_edge("e4", "a", "e"),
                contract_edge("e5", "b", "j"),
                contract_edge("e6", "j", "e"),
            ],
        );
        assert_activation_invalid(&nonconverging);
        let duplicate_heads = raw_document(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node("sp", NodeKind::Split, Some(json!({ "join": "j" }))),
                contract_node("a", NodeKind::Task, None),
                contract_node("b", NodeKind::Task, None),
                contract_node("j", NodeKind::Join, None),
                contract_node("e", NodeKind::End, None),
            ],
            vec![
                contract_edge("e1", "s", "sp"),
                contract_edge("e2", "sp", "a"),
                contract_edge("e3", "sp", "a"),
                contract_edge("e4", "sp", "b"),
                contract_edge("e5", "a", "j"),
                contract_edge("e6", "b", "j"),
                contract_edge("e7", "j", "e"),
            ],
        );
        assert_activation_invalid(&duplicate_heads);
    }

    #[test]
    fn authorization_and_selection_reads_lock_rows_inside_the_transaction() {
        assert!(ACTOR_PERMISSION.contains("FOR SHARE"), "{ACTOR_PERMISSION}");
        assert!(
            ACTOR_PERMISSION.contains("company_id=$1"),
            "{ACTOR_PERMISSION}"
        );
        assert!(
            ACTOR_PERMISSION.contains("scope_kind='holding'"),
            "{ACTOR_PERMISSION}"
        );
        assert!(
            ACTOR_PERMISSION.contains("revoked_at IS NULL"),
            "{ACTOR_PERMISSION}"
        );
        assert!(SELECTION_LOCK.contains("FOR SHARE"), "{SELECTION_LOCK}");
        assert!(
            SELECTION_LOCK.contains("default_workflow_selections"),
            "{SELECTION_LOCK}"
        );
        assert!(
            SELECTION_LOCK.contains("company_id=$1 AND product=$2"),
            "{SELECTION_LOCK}"
        );
    }

    #[test]
    fn active_pointer_writers_lock_the_scope_row() {
        assert!(ACTIVE_LOCK.contains("workflow_graph_active"), "{ACTIVE_LOCK}");
        assert!(ACTIVE_LOCK.contains("FOR UPDATE"), "{ACTIVE_LOCK}");
        assert!(
            ACTIVE_LOCK.contains("company_id=$1 AND product=$2 AND workflow=$3"),
            "{ACTIVE_LOCK}"
        );
    }

    fn assert_subflow_unavailable(document: &GraphDocument) {
        let installed = InstalledActions::new([
            (FlowKind::Journal, "post".to_owned()),
            (FlowKind::Invoice, "settle".to_owned()),
        ]);
        for error in [
            require_activation_safety(document).unwrap_err(),
            require_current_owner_contracts(document).unwrap_err(),
            require_installed_owner_actions(document, &installed).unwrap_err(),
            require_trusted_installed_owner_actions(document, Some(&installed)).unwrap_err(),
            require_trusted_installed_owner_actions(document, None).unwrap_err(),
        ] {
            assert_eq!(error.code, "GRAPH_PUBLICATION_SUBFLOW_UNAVAILABLE");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
    }

    #[test]
    fn subflow_nodes_fail_closed_at_publication() {
        let digest = "a".repeat(64);
        let pin = json!({
            "workflowId": "child",
            "version": 1,
            "digest": digest,
        });
        let sequential = GraphDocument::new(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node("sub", NodeKind::Subflow, Some(pin.clone())),
                contract_node("e", NodeKind::End, None),
            ],
            vec![
                contract_edge("e1", "s", "sub"),
                contract_edge("e2", "sub", "e"),
            ],
        )
        .unwrap();
        assert_subflow_unavailable(&sequential);
        assert_subflow_unavailable(&branch_document(
            NodeKind::Subflow,
            Some(pin.clone()),
            NodeKind::Task,
            None,
        ));
        assert_subflow_unavailable(&contract_document(Some(pin)));
        assert_subflow_unavailable(&contract_document(Some(json!({
            "steps": [{ "workflowId": "child" }],
        }))));
        let mut edge_pinned = contract_document(None);
        edge_pinned.edges[0].config = Some(json!({ "workflowId": "child" }));
        assert_subflow_unavailable(&edge_pinned);
        let operation_pinned = raw_document(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node(
                    "sub",
                    NodeKind::Subflow,
                    Some(json!({
                        "workflowId": "child",
                        "version": 1,
                        "digest": "a".repeat(64),
                        "operation": "finance.journal.post",
                    })),
                ),
                contract_node("e", NodeKind::End, None),
            ],
            vec![
                contract_edge("e1", "s", "sub"),
                contract_edge("e2", "sub", "e"),
            ],
        );
        assert_subflow_unavailable(&operation_pinned);
        assert_eq!(require_activation_safety(&contract_document(None)), Ok(()));
    }

    #[test]
    fn contract_keys_without_operation_are_rejected() {
        for config in [
            json!({
                "schemaVersion": 1,
                "fields": ["expectedVersion"],
                "outputFields": ["id", "status", "version"],
            }),
            json!({ "fields": ["expectedVersion"] }),
            json!({ "outputFields": ["id"] }),
            json!({ "schemaVersion": 1 }),
            json!({ "SCHEMAVERSION": 1, "Fields": ["expectedVersion"] }),
        ] {
            assert_activation_invalid(&contract_document(Some(config)));
        }
        let approval = GraphDocument::new(
            vec![
                contract_node("s", NodeKind::Start, None),
                contract_node(
                    "a",
                    NodeKind::Approval,
                    Some(json!({ "fields": ["expectedVersion"] })),
                ),
                contract_node("e", NodeKind::End, None),
            ],
            vec![contract_edge("e1", "s", "a"), contract_edge("e2", "a", "e")],
        )
        .unwrap();
        assert_activation_invalid(&approval);
        assert_eq!(
            require_activation_safety(&contract_document(Some(json!({ "label": "review" })))),
            Ok(())
        );
    }

    #[test]
    fn removed_contract_is_rejected_at_publish() {
        let active = pointer(3, 2);
        let installed = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        let stripped = contract_document(Some(json!({
            "schemaVersion": 1,
            "fields": ["expectedVersion"],
            "outputFields": ["id", "status", "version"],
        })));
        let error = plan_publish(3, Some(&active), &stripped, Some(&installed)).unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let declared = contract_document(Some(journal_contract(
            json!(1),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        let error =
            plan_publish(3, Some(&active), &declared, Some(&InstalledActions::default()))
                .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn template_import_old_authorization_is_rejected_at_publish() {
        let active = pointer(3, 2);
        let installed = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        let old_version = contract_document(Some(journal_contract(
            json!(99),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        let error = plan_publish(3, Some(&active), &old_version, Some(&installed)).unwrap_err();
        assert_eq!(error.code, "GRAPH_ACTION_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let old_fields = contract_document(Some(journal_contract(
            json!(1),
            json!(["expectedVersion", "removedField"]),
            json!(["id", "status", "version"]),
        )));
        let error = plan_publish(3, Some(&active), &old_fields, Some(&installed)).unwrap_err();
        assert_eq!(error.code, "GRAPH_ACTION_UNKNOWN_FIELD");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let current = contract_document(Some(journal_contract(
            json!(1),
            json!(["expectedVersion"]),
            json!(["id", "status", "version"]),
        )));
        assert_eq!(
            plan_publish(3, Some(&active), &current, Some(&installed)),
            Ok((4, 2))
        );
    }

    fn settle_template() -> (String, Vec<CapabilityRemap>, GraphDocument) {
        let document = contract_document(Some(json!({
            "operation": "commerce.invoice.settle",
            "schemaVersion": 1,
            "fields": ["expectedVersion", "date", "amount", "reference"],
            "outputFields": ["id", "outstandingMinor", "paymentId"],
        })));
        let binding = erpx_workflow_server::public::graph_action::ActionBinding {
            node_id: "t",
            owner: "invoice",
            action: "settle",
            schema_version: 1,
            fields: &["expectedVersion", "date", "amount", "reference"],
            output_fields: &["id", "outstandingMinor", "paymentId"],
        };
        let catalogue = owner_catalogue().unwrap();
        let template = erpx_workflow_server::public::graph_template::export_template(
            &document,
            &[binding],
            &catalogue,
            "tpl-settle",
            "Settle",
        )
        .unwrap();
        let remaps = template
            .capabilities()
            .iter()
            .map(|capability| CapabilityRemap {
                node_id: capability.node_id().to_owned(),
                to_owner: capability.owner().to_owned(),
                to_action: capability.action().to_owned(),
                to_schema_version: capability.schema_version(),
                fields: capability.fields().to_vec(),
                output_fields: capability.output_fields().to_vec(),
            })
            .collect();
        (template.encode().unwrap(), remaps, document)
    }

    #[test]
    fn template_publish_round_trips_exported_settle_template() {
        let (template_json, remaps, document) = settle_template();
        let installed = InstalledActions::new([(FlowKind::Invoice, "settle".to_owned())]);
        let active = pointer(3, 2);
        let planned =
            plan_template_publish(3, Some(&active), &template_json, &remaps, &installed).unwrap();
        assert_eq!(planned, (4, 2, document));
    }

    #[test]
    fn template_publish_rejects_secrets_uninstalled_and_stale() {
        let (template_json, remaps, _) = settle_template();
        let installed = InstalledActions::new([(FlowKind::Invoice, "settle".to_owned())]);
        let active = pointer(3, 2);
        let mut tampered: Value = serde_json::from_str(&template_json).unwrap();
        tampered
            .as_object_mut()
            .unwrap()
            .insert("apiSecret".to_owned(), json!("do-not-import"));
        let tampered = tampered.to_string();
        let error =
            plan_template_publish(3, Some(&active), &tampered, &remaps, &installed).unwrap_err();
        assert_eq!(error.code, "GRAPH_TEMPLATE_INVALID");
        let error = plan_template_publish(
            3,
            Some(&active),
            &template_json,
            &remaps,
            &InstalledActions::default(),
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let error =
            plan_template_publish(2, Some(&active), &template_json, &remaps, &installed)
                .unwrap_err();
        assert_eq!(error.code, "GRAPH_PUBLICATION_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error =
            plan_template_publish(3, Some(&active), &template_json, &[], &installed).unwrap_err();
        assert_eq!(error.code, "GRAPH_TEMPLATE_REMAP_INVALID");
    }

    fn migration_state(old: &GraphDocument) -> CheckpointState {
        let run = CheckpointScope::new("company-1", "run-1").unwrap();
        CheckpointState::for_document(run.clone(), "approve", 3, old, "a")
            .unwrap()
            .acquire_lease(0, &run)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &run,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("b"),
            })
            .unwrap()
            .release_lease(2, &run, 1)
            .unwrap()
    }

    fn linear_document(extra_approval: bool, drop_a: bool) -> GraphDocument {
        let mut nodes = vec![contract_node("s", NodeKind::Start, None)];
        if !drop_a {
            nodes.push(contract_node("a", NodeKind::Task, None));
        }
        nodes.push(contract_node("b", NodeKind::Task, None));
        if extra_approval {
            nodes.push(contract_node("appr", NodeKind::Approval, None));
        }
        nodes.push(contract_node("e", NodeKind::End, None));
        let mut edges = vec![contract_edge("e1", "s", if drop_a { "b" } else { "a" })];
        if !drop_a {
            edges.push(contract_edge("e2", "a", "b"));
        }
        if extra_approval {
            edges.push(contract_edge("e3", "b", "appr"));
            edges.push(contract_edge("e4", "appr", "e"));
        } else {
            edges.push(contract_edge("e3", "b", "e"));
        }
        GraphDocument::new(nodes, edges).unwrap()
    }

    #[test]
    fn in_flight_migration_allows_a_safe_future_approval() {
        let old = linear_document(false, false);
        let next = linear_document(true, false);
        let state = migration_state(&old);
        let plan = plan_in_flight_migration(&state, 3, &old, &next, 4).unwrap();
        assert_eq!(plan.key(), "mig-3-4");
        assert_eq!(plan.from_revision(), 3);
        assert_eq!(plan.to_revision(), 4);
        assert_eq!(plan.added_approvals(), ["appr"]);
        assert_eq!(plan.current_node(), Some("b"));
    }

    #[test]
    fn in_flight_migration_blocks_incompatible_work_and_other_pins() {
        let old = linear_document(false, false);
        let removed_a = linear_document(false, true);
        let state = migration_state(&old);
        assert!(plan_in_flight_migration(&state, 3, &old, &removed_a, 4).is_none());
        assert!(plan_in_flight_migration(&state, 2, &old, &old, 4).is_none());
        assert!(plan_in_flight_migration(&state, 3, &old, &old, 3).is_none());
    }

    #[test]
    fn in_flight_listing_excludes_terminal_runs() {
        assert!(IN_FLIGHT_RUNS.contains("workflow_graph_runs"));
        for status in ["'completed'", "'failed'", "'cancelled'"] {
            assert!(IN_FLIGHT_RUNS.contains(status), "{IN_FLIGHT_RUNS}");
        }
    }
}
