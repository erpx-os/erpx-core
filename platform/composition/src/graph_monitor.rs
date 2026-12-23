use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_workflow_server::public::graph_run::{
    CheckpointStatus, GraphRun, GraphRunScope, PgGraphRunStore,
};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

pub const READ_PERMISSION: &str = "workflow.graph.read";
pub const MAX_WORKFLOWS: usize = 64;
pub const MAX_PERMISSIONS: usize = 128;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MONITOR_INVALID",
        "A valid trusted work context, graph run scope, and time are required.",
    )
}

fn expired() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_MONITOR_CONTEXT_EXPIRED",
        "The trusted work context is no longer current.",
    )
}

fn denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_MONITOR_DENIED",
        "The trusted work context does not grant access to this graph run.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_MONITOR_SOURCE_INVALID",
        "The stored graph run does not match its requested scope.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_MONITOR_UNAVAILABLE",
        "The graph run store is unavailable.",
    )
}

fn audit_failed() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_MONITOR_AUDIT_FAILED",
        "The required audit record for this sensitive graph run read could not be written.",
    )
}

fn no_provenance() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MONITOR_AUDIT_PROVENANCE_MISSING",
        "The audit record carries no valid provenance.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sensitivity {
    Operational,
    Sensitive,
}

impl Sensitivity {
    pub fn for_status(status: &str) -> Self {
        match status {
            "pending" | "paused" | "completed" | "cancelled" => Self::Operational,
            _ => Self::Sensitive,
        }
    }

    pub fn for_checkpoint(status: CheckpointStatus, run_status: &str) -> Self {
        match (status, run_status) {
            (CheckpointStatus::Finished, "completed") => Self::Operational,
            (CheckpointStatus::Waiting, "pending" | "paused" | "cancelled") => {
                Self::Operational
            }
            _ => Self::Sensitive,
        }
    }

    pub fn audit_required(&self) -> bool {
        matches!(self, Self::Sensitive)
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Operational => "operational",
            Self::Sensitive => "sensitive",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonitorContext {
    pub user: String,
    pub company: CompanyId,
    pub product: String,
    pub workflows: Vec<String>,
    pub permissions: Vec<String>,
    pub expires_at: i64,
    pub fresh_until: Option<i64>,
}

impl MonitorContext {
    pub fn from_work(
        current: &AuthorizedWorkContext,
        product: String,
        workflows: Vec<String>,
    ) -> Self {
        let iam = current.command_iam_metadata();
        let mut expires_at = current.expires_at();
        if let Some(fresh_until) = iam.fresh_until {
            expires_at = expires_at.min(fresh_until);
        }
        if let Some(emergency_until) = iam.emergency_until {
            expires_at = expires_at.min(emergency_until);
        }
        Self {
            user: current.user_id().as_str().to_owned(),
            company: current.selection().workspace().company_id.clone(),
            product,
            workflows,
            permissions: iam.permissions.clone(),
            expires_at,
            fresh_until: iam.fresh_until,
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if ok_id(&self.user)
            && ok_id(self.company.as_str())
            && ok_id(&self.product)
            && self.expires_at > 0
            && self.fresh_until.map_or(true, |fresh_until| fresh_until > 0)
            && self.workflows.len() <= MAX_WORKFLOWS
            && self.workflows.iter().all(|workflow| ok_id(workflow))
            && self.permissions.len() <= MAX_PERMISSIONS
            && self.permissions.iter().all(|permission| ok_id(permission))
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }

    pub fn denied_projection(&self, workflow: &str, now: i64) -> Option<AuditProjection> {
        if now <= 0 || !ok_id(workflow) || self.validate().is_err() || live(self, now).is_err() {
            return None;
        }
        if !self.workflows.iter().any(|approved| approved == workflow) {
            return None;
        }
        let projection = AuditProjection {
            actor: self.user.clone(),
            company: self.company.clone(),
            product: self.product.clone(),
            workflow: workflow.to_owned(),
            sensitivity: Sensitivity::Sensitive,
            outcome: AuditOutcome::Denied,
            at: now,
        };
        projection.validate().ok()?;
        Some(projection)
    }
}

fn live(context: &MonitorContext, now: i64) -> Result<(), BusinessError> {
    if now <= 0 {
        return Err(invalid());
    }
    if context.expires_at <= now
        || context
            .fresh_until
            .is_some_and(|fresh_until| fresh_until <= now)
    {
        return Err(expired());
    }
    Ok(())
}

fn authorize_fields(
    context: &MonitorContext,
    company: &CompanyId,
    product: &str,
    workflow: &str,
    now: i64,
) -> Result<(), BusinessError> {
    context.validate()?;
    live(context, now)?;
    if context.company != *company || context.product != product {
        return Err(denied());
    }
    if !context.workflows.iter().any(|w| w == workflow) {
        return Err(denied());
    }
    if !context
        .permissions
        .iter()
        .any(|permission| permission == READ_PERMISSION)
    {
        return Err(denied());
    }
    Ok(())
}

fn in_scope(context: &MonitorContext, run: &GraphRun) -> bool {
    run.company == context.company
        && run.product == context.product
        && context.workflows.iter().any(|workflow| workflow == &run.workflow)
}

pub fn authorize(
    context: &MonitorContext,
    scope: &GraphRunScope,
    now: i64,
) -> Result<(), BusinessError> {
    scope.validate().map_err(|_| invalid())?;
    authorize_fields(
        context,
        &scope.company,
        &scope.product,
        &scope.workflow,
        now,
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct RunView {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
    pub start_node: String,
    pub version: i64,
    pub status: String,
    pub cursor_node: Option<String>,
    pub cursor_seq: i64,
    pub lease_held: bool,
    pub lease_fence: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub steps: Vec<String>,
    pub sensitivity: Sensitivity,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReadAudit {
    pub actor: String,
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub run_key: String,
    pub status: String,
    pub sensitivity: Sensitivity,
    pub at: i64,
}

impl ReadAudit {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if ok_id(&self.actor)
            && ok_id(self.company.as_str())
            && ok_id(&self.product)
            && ok_id(&self.workflow)
            && ok_id(&self.run_key)
            && ok_id(&self.status)
            && self.at > 0
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }

    pub fn audit_required(&self) -> bool {
        self.sensitivity.audit_required()
    }

    pub fn projection(&self) -> AuditProjection {
        AuditProjection {
            actor: self.actor.clone(),
            company: self.company.clone(),
            product: self.product.clone(),
            workflow: self.workflow.clone(),
            sensitivity: self.sensitivity,
            outcome: AuditOutcome::Granted,
            at: self.at,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuditReceipt {
    pub id: String,
    pub at: i64,
}

impl AuditReceipt {
    pub fn validate(&self, audit: &ReadAudit) -> Result<(), BusinessError> {
        if ok_id(&self.id) && self.at >= audit.at && self.at > 0 {
            Ok(())
        } else {
            Err(no_provenance())
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuditOutcome {
    Granted,
    Denied,
}

impl AuditOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Denied => "denied",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuditProjection {
    pub actor: String,
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub sensitivity: Sensitivity,
    pub outcome: AuditOutcome,
    pub at: i64,
}

impl AuditProjection {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if ok_id(&self.actor)
            && ok_id(self.company.as_str())
            && ok_id(&self.product)
            && ok_id(&self.workflow)
            && self.at > 0
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }

    pub fn audit_required(&self) -> bool {
        match self.outcome {
            AuditOutcome::Denied => true,
            AuditOutcome::Granted => self.sensitivity.audit_required(),
        }
    }
}

pub trait AuditSink: Send + Sync {
    fn record(&self, audit: &ReadAudit) -> Result<AuditReceipt, BusinessError>;
    fn record_denied(&self, projection: &AuditProjection) -> Result<AuditReceipt, BusinessError>;
}

fn record_denied(sink: &dyn AuditSink, context: &MonitorContext, workflow: &str, now: i64) {
    if let Some(projection) = context.denied_projection(workflow, now) {
        let _ = sink.record_denied(&projection);
    }
}

fn server_permission(
    context: &MonitorContext,
    granted: bool,
    workflow: &str,
    now: i64,
    sink: &dyn AuditSink,
) -> Result<(), BusinessError> {
    if granted {
        return Ok(());
    }
    record_denied(sink, context, workflow, now);
    Err(denied())
}

fn nested_payload(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::String(text) => !text.trim().is_empty(),
        serde_json::Value::Array(items) => items.iter().any(nested_payload),
        serde_json::Value::Object(map) => map.iter().any(|(key, value)| {
            let key: String = key
                .to_ascii_lowercase()
                .chars()
                .filter(|part| part.is_ascii_alphanumeric())
                .collect();
            if [
                "failure",
                "failurecode",
                "failurereason",
                "error",
                "errorcode",
                "errormessage",
                "exception",
                "approval",
                "approver",
                "approved",
                "approvedby",
                "permission",
                "permissions",
                "retry",
                "retryreason",
                "reason",
                "message",
                "detail",
                "details",
                "payload",
                "token",
                "secret",
                "lease",
                "finishkey",
            ]
            .contains(&key.as_str())
            {
                !matches!(value, serde_json::Value::Null)
            } else {
                nested_payload(value)
            }
        }),
        serde_json::Value::Number(_) | serde_json::Value::Bool(_) => true,
        serde_json::Value::Null => false,
    }
}

fn has_nested_payload(output: &str) -> bool {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return false;
    }
    match serde_json::from_str::<serde_json::Value>(trimmed) {
        Ok(value) => nested_payload(&value),
        Err(_) => true,
    }
}

fn project(
    run: &GraphRun,
    context: &MonitorContext,
    now: i64,
) -> Result<(RunView, ReadAudit), BusinessError> {
    authorize_fields(context, &run.company, &run.product, &run.workflow, now)?;
    let mut stored = run.clone();
    if stored.lease_token.is_none() && stored.lease_until.is_some() {
        if stored.lease_until.is_some_and(|until| until <= 0) {
            return Err(source_invalid());
        }
        stored.lease_until = None;
    }
    if stored.validate().is_err() {
        return Err(source_invalid());
    }
    let version = u64::try_from(run.version).map_err(|_| source_invalid())?;
    let revision = u64::try_from(run.cursor_seq).map_err(|_| source_invalid())?;
    let checkpoint = &run.checkpoint;
    let cursor_coherent = if checkpoint.revision() == 0 {
        run.cursor_node.is_none()
    } else {
        checkpoint.current_node() == run.cursor_node.as_deref()
    };
    let start_coherent = if checkpoint.steps().is_empty() {
        if checkpoint.is_finished() {
            false
        } else {
            checkpoint.current_node() == Some(run.start_node.as_str())
        }
    } else {
        checkpoint.is_completed(run.start_node.as_str())
    };
    let coherent = checkpoint.scope().tenant_id() == run.company.as_str()
        && checkpoint.scope().run_id() == run.run_key
        && checkpoint.pin().graph_id() == run.workflow
        && checkpoint.pin().graph_revision() == version
        && checkpoint.revision() == revision
        && start_coherent
        && checkpoint.is_finished() == (run.status == "completed")
        && cursor_coherent
        && u64::try_from(run.lease_fence).ok() == Some(checkpoint.lease_generation());
    if !coherent {
        return Err(source_invalid());
    }
    let lease_held = run.lease_until.is_some_and(|until| until > now);
    let base_sensitivity = Sensitivity::for_checkpoint(checkpoint.status(), &run.status);
    let finished_operational = checkpoint.status() == CheckpointStatus::Finished
        && run.status == "completed"
        && checkpoint.current_node().is_none()
        && checkpoint.finish_key().is_some_and(ok_id)
        && !lease_held
        && run.lease_token.is_none()
        && checkpoint.loops().is_empty()
        && checkpoint
            .steps()
            .iter()
            .all(|step| step.key().is_empty() && !has_nested_payload(step.output()));
    let pending_operational = run.status == "pending"
        && !lease_held
        && run.lease_token.is_none()
        && checkpoint.lease_generation() == 0
        && checkpoint.revision() <= 1
        && checkpoint.finish_key().is_none()
        && checkpoint
            .steps()
            .iter()
            .all(|step| step.key().is_empty() && !has_nested_payload(step.output()))
        && checkpoint.loops().is_empty();
    let resting_operational = matches!(run.status.as_str(), "paused" | "cancelled")
        && !lease_held
        && run.lease_token.is_none()
        && checkpoint.lease_generation() == 0
        && checkpoint.revision() <= 1
        && checkpoint.finish_key().is_none()
        && checkpoint
            .steps()
            .iter()
            .all(|step| step.key().is_empty() && !has_nested_payload(step.output()))
        && checkpoint.loops().is_empty();
    let sensitivity = if matches!(base_sensitivity, Sensitivity::Operational)
        && !finished_operational
        && !pending_operational
        && !resting_operational
    {
        Sensitivity::Sensitive
    } else {
        base_sensitivity
    };
    let view = RunView {
        company: run.company.clone(),
        product: run.product.clone(),
        workflow: run.workflow.clone(),
        run_key: run.run_key.clone(),
        start_node: run.start_node.clone(),
        version: run.version,
        status: run.status.clone(),
        cursor_node: run.cursor_node.clone(),
        cursor_seq: run.cursor_seq,
        lease_held,
        lease_fence: run.lease_fence,
        created_at: run.created_at,
        updated_at: run.updated_at,
        steps: checkpoint
            .steps()
            .iter()
            .map(|step| step.node_id().to_owned())
            .collect(),
        sensitivity,
    };
    let audit = ReadAudit {
        actor: context.user.clone(),
        company: run.company.clone(),
        product: run.product.clone(),
        workflow: run.workflow.clone(),
        run_key: run.run_key.clone(),
        status: run.status.clone(),
        sensitivity,
        at: now,
    };
    audit.validate().map_err(|_| source_invalid())?;
    Ok((view, audit))
}

pub fn view(
    run: &GraphRun,
    context: &MonitorContext,
    now: i64,
    sink: &dyn AuditSink,
) -> Result<RunView, BusinessError> {
    let (view, audit) = match project(run, context, now) {
        Ok(pair) => pair,
        Err(error) => {
            record_denied(sink, context, &run.workflow, now);
            return Err(error);
        }
    };
    if audit.audit_required() {
        let receipt = sink.record(&audit).map_err(|_| audit_failed())?;
        receipt.validate(&audit)?;
    }
    Ok(view)
}

fn matches_scope(run: &GraphRun, scope: &GraphRunScope) -> bool {
    run.company == scope.company
        && run.product == scope.product
        && run.workflow == scope.workflow
        && run.run_key == scope.run_key
}

fn load_error(error: Error) -> BusinessError {
    match error {
        Error::Business(_) => source_invalid(),
        Error::Persistence(_) => unavailable(),
    }
}

pub async fn load(
    store: &PgGraphRunStore,
    connection: &mut PgConnection,
    context: &MonitorContext,
    scope: &GraphRunScope,
    now: i64,
    sink: &dyn AuditSink,
) -> Result<Option<RunView>, Error> {
    if let Err(error) = authorize(context, scope, now) {
        record_denied(sink, context, &scope.workflow, now);
        return Err(error.into());
    }
    let run = match store.load(connection, scope).await {
        Ok(run) => run,
        Err(error) => return Err(load_error(error).into()),
    };
    let Some(run) = run else {
        return Ok(None);
    };
    if !matches_scope(&run, scope) {
        record_denied(sink, context, &scope.workflow, now);
        return Err(source_invalid().into());
    }
    Ok(Some(view(&run, context, now, sink)?))
}

pub fn read_run(
    current: &AuthorizedWorkContext,
    product: String,
    workflows: Vec<String>,
    run: &GraphRun,
    now: i64,
    sink: &dyn AuditSink,
) -> Result<RunView, BusinessError> {
    let context = MonitorContext::from_work(current, product, workflows);
    server_permission(
        &context,
        current.has_permission(READ_PERMISSION),
        &run.workflow,
        now,
        sink,
    )?;
    view(run, &context, now, sink)
}

pub async fn load_scoped(
    store: &PgGraphRunStore,
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    product: String,
    workflows: Vec<String>,
    scope: &GraphRunScope,
    now: i64,
    sink: &dyn AuditSink,
) -> Result<Option<RunView>, Error> {
    let context = MonitorContext::from_work(current, product, workflows);
    server_permission(
        &context,
        current.has_permission(READ_PERMISSION),
        &scope.workflow,
        now,
        sink,
    )?;
    load(store, connection, &context, scope, now, sink).await
}

const AUDIT_INSERT: &str = "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES(gen_random_uuid()::text,gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$8,$9)";

fn audit_action(outcome: AuditOutcome) -> &'static str {
    match outcome {
        AuditOutcome::Granted => READ_PERMISSION,
        AuditOutcome::Denied => "workflow.graph.read.denied",
    }
}

async fn record_projection(
    connection: &mut PgConnection,
    assignment: &str,
    projection: &AuditProjection,
    record_id: &str,
    record_version: i64,
) -> Result<(), BusinessError> {
    projection.validate()?;
    if !ok_id(assignment) || !ok_id(record_id) {
        return Err(audit_failed());
    }
    let purpose = serde_json::json!({
        "companyId": projection.company.as_str(),
        "product": &projection.product,
        "workflow": &projection.workflow,
        "sensitivity": projection.sensitivity.as_str(),
        "outcome": projection.outcome.as_str(),
    })
    .to_string();
    let authority = serde_json::json!({
        "kind": "trusted_work_context",
        "companyId": projection.company.as_str(),
        "assignmentId": assignment,
    })
    .to_string();
    let inserted = sqlx::query(AUDIT_INSERT)
        .bind(&projection.actor)
        .bind(assignment)
        .bind(audit_action(projection.outcome))
        .bind("workflow_graph_run")
        .bind(record_id)
        .bind(record_version)
        .bind(purpose)
        .bind(projection.at)
        .bind(authority)
        .execute(&mut *connection)
        .await
        .map_err(|_| audit_failed())?;
    if inserted.rows_affected() == 1 {
        Ok(())
    } else {
        Err(audit_failed())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MonitorDecision {
    Granted(Option<RunView>),
    Denied {
        error: BusinessError,
        projection: Option<AuditProjection>,
        assignment: String,
    },
}

impl MonitorDecision {
    fn denied(
        context: &MonitorContext,
        assignment: &str,
        workflow: &str,
        now: i64,
        error: BusinessError,
    ) -> Self {
        Self::Denied {
            error,
            projection: context.denied_projection(workflow, now),
            assignment: assignment.to_owned(),
        }
    }

    pub fn error(&self) -> Option<&BusinessError> {
        match self {
            Self::Granted(_) => None,
            Self::Denied { error, .. } => Some(error),
        }
    }

    pub async fn record_denied(
        &self,
        connection: &mut PgConnection,
    ) -> Result<(), BusinessError> {
        match self {
            Self::Granted(_) => Ok(()),
            Self::Denied {
                projection: Some(projection),
                assignment,
                ..
            } => {
                let record_id = projection.workflow.clone();
                record_projection(connection, assignment, projection, &record_id, 0).await
            }
            Self::Denied {
                projection: None, ..
            } => Ok(()),
        }
    }
}

pub async fn load_decision(
    store: &PgGraphRunStore,
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    product: String,
    workflows: Vec<String>,
    scope: &GraphRunScope,
    now: i64,
) -> Result<MonitorDecision, Error> {
    let context = MonitorContext::from_work(current, product, workflows);
    let assignment = current.selection().assignment().id.as_str().to_owned();
    if !current.has_permission(READ_PERMISSION) {
        return Ok(MonitorDecision::denied(
            &context,
            &assignment,
            &scope.workflow,
            now,
            denied(),
        ));
    }
    if let Err(error) = authorize(&context, scope, now) {
        return Ok(MonitorDecision::denied(
            &context,
            &assignment,
            &scope.workflow,
            now,
            error,
        ));
    }
    let run = match store.load(connection, scope).await {
        Ok(run) => run,
        Err(error) => return Err(load_error(error).into()),
    };
    let Some(run) = run else {
        return Ok(MonitorDecision::Granted(None));
    };
    if !matches_scope(&run, scope) {
        return Ok(MonitorDecision::denied(
            &context,
            &assignment,
            &scope.workflow,
            now,
            source_invalid(),
        ));
    }
    let (view, audit) = match project(&run, &context, now) {
        Ok(pair) => pair,
        Err(error) => {
            return Ok(MonitorDecision::denied(
                &context,
                &assignment,
                &run.workflow,
                now,
                error,
            ));
        }
    };
    if audit.audit_required() {
        let projection = audit.projection();
        let version = view.version;
        record_projection(connection, &assignment, &projection, &audit.run_key, version).await?;
    }
    Ok(MonitorDecision::Granted(Some(view)))
}

fn granted(decision: &MonitorDecision) -> Result<Option<RunView>, BusinessError> {
    match decision {
        MonitorDecision::Granted(run) => Ok(run.clone()),
        MonitorDecision::Denied { error, .. } => Err(error.clone()),
    }
}

pub async fn load_scoped_durable(
    store: &PgGraphRunStore,
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    product: String,
    workflows: Vec<String>,
    scope: &GraphRunScope,
    now: i64,
) -> Result<Option<RunView>, Error> {
    let decision = load_decision(store, connection, current, product, workflows, scope, now).await?;
    match granted(&decision) {
        Ok(run) => Ok(run),
        Err(error) => {
            decision.record_denied(connection).await?;
            Err(error.into())
        }
    }
}

pub const MAX_PAGE_SIZE: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct PageRequest {
    pub limit: usize,
    pub after: Option<String>,
}

impl PageRequest {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.limit == 0 || self.limit > MAX_PAGE_SIZE {
            return Err(invalid());
        }
        if self.after.as_deref().is_some_and(|after| !ok_id(after)) {
            return Err(invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryPage {
    pub items: Vec<RunView>,
    pub next_cursor: Option<String>,
    pub total: usize,
}

fn cursor_for(context: &MonitorContext, workflow: &str, run_key: &str) -> String {
    let mut first: u64 = 0xcbf2_9ce4_8422_2325;
    let mut second: u64 = 0x9e37_79b9_7f4a_7c15;
    for byte in context
        .company
        .as_str()
        .bytes()
        .chain([0])
        .chain(context.product.bytes())
        .chain([0])
        .chain(workflow.bytes())
        .chain([0])
        .chain(run_key.bytes())
    {
        first ^= u64::from(byte);
        first = first.wrapping_mul(0x0000_0100_0000_01b3);
        second = second
            .wrapping_add(u64::from(byte))
            .rotate_left(5)
            .wrapping_mul(0xbf58_476d_1ce4_e5b9);
    }
    format!("v1-{first:016x}{second:016x}")
}

pub fn history(
    runs: &[GraphRun],
    context: &MonitorContext,
    now: i64,
    page: &PageRequest,
    sink: &dyn AuditSink,
) -> Result<HistoryPage, BusinessError> {
    context.validate()?;
    live(context, now)?;
    page.validate()?;
    if !context
        .permissions
        .iter()
        .any(|permission| permission == READ_PERMISSION)
    {
        for workflow in &context.workflows {
            record_denied(sink, context, workflow, now);
        }
        return Err(denied());
    }
    let mut scoped: Vec<&GraphRun> =
        runs.iter().filter(|run| in_scope(context, run)).collect();
    scoped.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| b.run_key.cmp(&a.run_key))
            .then_with(|| b.workflow.cmp(&a.workflow))
    });
    let total = scoped.len();
    let start = match &page.after {
        None => 0,
        Some(after) => match scoped
            .iter()
            .position(|run| cursor_for(context, &run.workflow, &run.run_key) == *after)
        {
            Some(index) => index + 1,
            None => return Err(invalid()),
        },
    };
    let end = (start + page.limit).min(total);
    let mut items = Vec::with_capacity(end - start);
    for run in &scoped[start..end] {
        items.push(view(run, context, now, sink)?);
    }
    let next_cursor = if end < total {
        items
            .last()
            .map(|item| cursor_for(context, &item.workflow, &item.run_key))
    } else {
        None
    };
    Ok(HistoryPage {
        items,
        next_cursor,
        total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_workflow_server::public::graph_run::CheckpointState;

    fn company(id: &str) -> CompanyId {
        CompanyId::new(id).unwrap()
    }

    fn context() -> MonitorContext {
        MonitorContext {
            user: "user-1".into(),
            company: company("company-1"),
            product: "finance".into(),
            workflows: vec!["approve".into()],
            permissions: vec![READ_PERMISSION.into()],
            expires_at: 2_000,
            fresh_until: Some(2_000),
        }
    }

    fn scope() -> GraphRunScope {
        GraphRunScope {
            company: company("company-1"),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-1".into(),
        }
    }

    fn run() -> GraphRun {
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"running","revision":1,"leaseGeneration":1,"currentNode":"b","steps":[{"nodeId":"a","key":"step-secret-key","output":"payload-secret"}],"loops":[],"finishKey":null}"#,
        )
        .unwrap();
        GraphRun {
            company: company("company-1"),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-1".into(),
            start_node: "a".into(),
            version: 1,
            status: "running".into(),
            cursor_node: Some("b".into()),
            cursor_seq: 1,
            lease_token: Some("lease-token-secret-123456".into()),
            lease_fence: 1,
            lease_until: Some(1_500),
            created_at: 900,
            updated_at: 950,
            checkpoint,
        }
    }

    fn run_at(key: &str, status: &str, updated_at: i64) -> GraphRun {
        let finished = status == "completed";
        let checkpoint_status = if finished { "finished" } else { "running" };
        let body = r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"running","revision":1,"leaseGeneration":1,"currentNode":"b","steps":[{"nodeId":"a","key":"step-secret-key","output":"payload-secret"}],"loops":[],"finishKey":null}"#
            .replace("run-1", key)
            .replace(
                "\"status\":\"running\"",
                &format!("\"status\":\"{checkpoint_status}\""),
            );
        let body = if finished {
            body.replace("\"currentNode\":\"b\"", "\"currentNode\":null")
                .replace("\"finishKey\":null", "\"finishKey\":\"finish-key-1\"")
        } else {
            body
        };
        let mut value = run();
        value.run_key = key.into();
        value.status = status.into();
        value.created_at = 700;
        value.updated_at = updated_at;
        if finished {
            value.cursor_node = None;
            value.lease_token = None;
            value.lease_until = None;
        }
        value.checkpoint = CheckpointState::parse(&body).unwrap();
        value
    }

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    struct Sink {
        result: Result<AuditReceipt, BusinessError>,
        seen: std::sync::Mutex<Vec<ReadAudit>>,
        denied: std::sync::Mutex<Vec<AuditProjection>>,
    }

    impl Sink {
        fn ok() -> Self {
            Self {
                result: Ok(AuditReceipt {
                    id: "audit-1".into(),
                    at: 1_000,
                }),
                seen: std::sync::Mutex::new(Vec::new()),
                denied: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn failing() -> Self {
            Self {
                result: Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "SINK_DOWN",
                    "The sink is down.",
                )),
                seen: std::sync::Mutex::new(Vec::new()),
                denied: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn receipt(receipt: AuditReceipt) -> Self {
            Self {
                result: Ok(receipt),
                seen: std::sync::Mutex::new(Vec::new()),
                denied: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn seen(&self) -> Vec<ReadAudit> {
            self.seen.lock().unwrap().clone()
        }

        fn seen_denied(&self) -> Vec<AuditProjection> {
            self.denied.lock().unwrap().clone()
        }
    }

    impl AuditSink for Sink {
        fn record(&self, audit: &ReadAudit) -> Result<AuditReceipt, BusinessError> {
            self.seen.lock().unwrap().push(audit.clone());
            self.result.clone()
        }

        fn record_denied(
            &self,
            projection: &AuditProjection,
        ) -> Result<AuditReceipt, BusinessError> {
            self.denied.lock().unwrap().push(projection.clone());
            self.result.clone()
        }
    }

    #[test]
    fn authorize_accepts_exact_scoped_context() {
        assert!(authorize(&context(), &scope(), 1_000).is_ok());
        let mut scoped = context();
        scoped.workflows = vec!["settle".into(), "approve".into()];
        assert!(authorize(&scoped, &scope(), 1_000).is_ok());
    }

    #[test]
    fn authorize_denies_expired_foreign_and_unscoped_contexts() {
        assert_eq!(
            code(authorize(&context(), &scope(), 2_000)),
            "GRAPH_MONITOR_CONTEXT_EXPIRED"
        );
        assert_eq!(
            authorize(&context(), &scope(), 2_000).unwrap_err().kind,
            FailureKind::Forbidden
        );
        let mut foreign = scope();
        foreign.company = company("company-2");
        assert_eq!(
            code(authorize(&context(), &foreign, 1_000)),
            "GRAPH_MONITOR_DENIED"
        );
        let mut foreign = scope();
        foreign.product = "crm".into();
        assert_eq!(
            code(authorize(&context(), &foreign, 1_000)),
            "GRAPH_MONITOR_DENIED"
        );
        let mut scoped = context();
        scoped.workflows = vec!["settle".into()];
        assert_eq!(
            code(authorize(&scoped, &scope(), 1_000)),
            "GRAPH_MONITOR_DENIED"
        );
        let mut unprivileged = context();
        unprivileged.permissions = vec!["workflow.graph.start".into()];
        assert_eq!(
            code(authorize(&unprivileged, &scope(), 1_000)),
            "GRAPH_MONITOR_DENIED"
        );
        let mut unscoped = context();
        unscoped.workflows = Vec::new();
        assert_eq!(
            code(authorize(&unscoped, &scope(), 1_000)),
            "GRAPH_MONITOR_DENIED"
        );
        let mut stale = context();
        stale.fresh_until = Some(500);
        assert_eq!(
            code(authorize(&stale, &scope(), 1_000)),
            "GRAPH_MONITOR_CONTEXT_EXPIRED"
        );
        assert_eq!(
            authorize(&stale, &scope(), 1_000).unwrap_err().kind,
            FailureKind::Forbidden
        );
        assert!(authorize(&stale, &scope(), 499).is_ok());
    }

    #[test]
    fn authorize_rejects_invalid_context_scope_and_time() {
        let mut bad = context();
        bad.user = String::new();
        assert_eq!(
            code(authorize(&bad, &scope(), 1_000)),
            "GRAPH_MONITOR_INVALID"
        );
        let mut bad = context();
        bad.product = "bad\tproduct".into();
        assert_eq!(
            code(authorize(&bad, &scope(), 1_000)),
            "GRAPH_MONITOR_INVALID"
        );
        let mut bad_scope = scope();
        bad_scope.run_key = String::new();
        assert_eq!(
            code(authorize(&context(), &bad_scope, 1_000)),
            "GRAPH_MONITOR_INVALID"
        );
        assert_eq!(
            code(authorize(&context(), &scope(), 0)),
            "GRAPH_MONITOR_INVALID"
        );
        let mut bad = context();
        bad.fresh_until = Some(0);
        assert_eq!(
            code(authorize(&bad, &scope(), 1_000)),
            "GRAPH_MONITOR_INVALID"
        );
    }

    #[test]
    fn sensitivity_requires_audit_only_for_live_or_failed_runs() {
        assert_eq!(Sensitivity::for_status("running"), Sensitivity::Sensitive);
        assert_eq!(Sensitivity::for_status("failed"), Sensitivity::Sensitive);
        assert_eq!(Sensitivity::for_status("pending"), Sensitivity::Operational);
        assert_eq!(Sensitivity::for_status("paused"), Sensitivity::Operational);
        assert_eq!(
            Sensitivity::for_status("completed"),
            Sensitivity::Operational
        );
        assert_eq!(
            Sensitivity::for_status("cancelled"),
            Sensitivity::Operational
        );
        assert!(Sensitivity::Sensitive.audit_required());
        assert!(!Sensitivity::Operational.audit_required());
        assert_eq!(Sensitivity::Sensitive.as_str(), "sensitive");
    }

    #[test]
    fn view_excludes_lease_token_and_payloads() {
        let sink = Sink::ok();
        let view = view(&run(), &context(), 1_000, &sink).unwrap();
        let seen = sink.seen();
        assert_eq!(seen.len(), 1);
        let audit = &seen[0];
        assert_eq!(view.company, company("company-1"));
        assert_eq!(view.product, "finance");
        assert_eq!(view.workflow, "approve");
        assert_eq!(view.run_key, "run-1");
        assert_eq!(view.start_node, "a");
        assert_eq!(view.version, 1);
        assert_eq!(view.status, "running");
        assert_eq!(view.cursor_node.as_deref(), Some("b"));
        assert_eq!(view.cursor_seq, 1);
        assert!(view.lease_held);
        assert_eq!(view.lease_fence, 1);
        assert_eq!(view.created_at, 900);
        assert_eq!(view.updated_at, 950);
        assert_eq!(view.steps, vec!["a".to_owned()]);
        assert_eq!(view.sensitivity, Sensitivity::Sensitive);
        assert_eq!(audit.actor, "user-1");
        assert_eq!(audit.company, company("company-1"));
        assert_eq!(audit.product, "finance");
        assert_eq!(audit.workflow, "approve");
        assert_eq!(audit.run_key, "run-1");
        assert_eq!(audit.status, "running");
        assert_eq!(audit.sensitivity, Sensitivity::Sensitive);
        assert!(audit.audit_required());
        assert_eq!(audit.at, 1_000);
        let shown = format!("{view:?}{audit:?}");
        assert!(!shown.contains("lease-token-secret-123456"));
        assert!(!shown.contains("payload-secret"));
        assert!(!shown.contains("step-secret-key"));
    }

    #[test]
    fn view_reports_expired_lease_as_not_held() {
        let sink = Sink::receipt(AuditReceipt {
            id: "audit-1".into(),
            at: 1_600,
        });
        let view = view(&run(), &context(), 1_600, &sink).unwrap();
        assert!(!view.lease_held);
        assert_eq!(sink.seen().len(), 1);
    }

    #[test]
    fn view_rejects_foreign_expired_and_incoherent_runs() {
        let sink = Sink::ok();
        let mut foreign = run();
        foreign.company = company("company-2");
        assert_eq!(
            code(view(&foreign, &context(), 1_000, &sink)),
            "GRAPH_MONITOR_DENIED"
        );
        assert_eq!(
            code(view(&run(), &context(), 2_000, &sink)),
            "GRAPH_MONITOR_CONTEXT_EXPIRED"
        );
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-9","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"running","revision":1,"leaseGeneration":1,"currentNode":"b","steps":[{"nodeId":"a","key":"step-secret-key","output":"payload-secret"}],"loops":[],"finishKey":null}"#,
        )
        .unwrap();
        let mut incoherent = run();
        incoherent.checkpoint = checkpoint;
        assert_eq!(
            code(view(&incoherent, &context(), 1_000, &sink)),
            "GRAPH_MONITOR_SOURCE_INVALID"
        );
        assert!(sink.seen().is_empty());
        let denied = sink.seen_denied();
        assert_eq!(denied.len(), 2);
        let shown = format!("{denied:?}");
        for secret in [
            "run-1",
            "company-2",
            "company-9",
            "lease-token-secret-123456",
            "payload-secret",
            "step-secret-key",
        ] {
            assert!(!shown.contains(secret));
        }
    }

    #[test]
    fn view_fails_closed_when_sensitive_audit_sink_errors() {
        let sink = Sink::failing();
        let error = view(&run(), &context(), 1_000, &sink).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_AUDIT_FAILED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen()[0].sensitivity, Sensitivity::Sensitive);
    }

    #[test]
    fn view_rejects_sensitive_audit_without_provenance() {
        for receipt in [
            AuditReceipt {
                id: String::new(),
                at: 1_000,
            },
            AuditReceipt {
                id: "bad\tid".into(),
                at: 1_000,
            },
            AuditReceipt {
                id: "audit-1".into(),
                at: 0,
            },
            AuditReceipt {
                id: "audit-1".into(),
                at: 999,
            },
        ] {
            let sink = Sink::receipt(receipt);
            assert_eq!(
                code(view(&run(), &context(), 1_000, &sink)),
                "GRAPH_MONITOR_AUDIT_PROVENANCE_MISSING"
            );
            assert_eq!(sink.seen().len(), 1);
        }
    }

    #[test]
    fn view_rejects_missing_actor_before_recording() {
        let sink = Sink::ok();
        let mut bad = context();
        bad.user = String::new();
        assert_eq!(
            code(view(&run(), &bad, 1_000, &sink)),
            "GRAPH_MONITOR_INVALID"
        );
        assert!(sink.seen().is_empty());
    }

    #[test]
    fn view_denies_stale_role_without_recording_audit() {
        let sink = Sink::ok();
        let mut stale = context();
        stale.fresh_until = Some(500);
        assert_eq!(
            code(view(&run(), &stale, 1_000, &sink)),
            "GRAPH_MONITOR_CONTEXT_EXPIRED"
        );
        assert!(sink.seen().is_empty());
    }

    #[test]
    fn view_operational_result_does_not_require_audit_record() {
        let sink = Sink::failing();
        let settled = genesis("a");
        let view = view(&settled, &context(), 1_000, &sink).unwrap();
        assert_eq!(view.sensitivity, Sensitivity::Operational);
        assert!(sink.seen().is_empty());
    }

    #[test]
    fn history_paginates_scoped_runs_and_audits_sensitive_items() {
        let sink = Sink::ok();
        let mut foreign = run_at("run-9", "running", 999);
        foreign.company = company("company-2");
        let mut other_product = run_at("run-8", "running", 998);
        other_product.product = "crm".into();
        let mut unscoped = run_at("run-7", "failed", 997);
        unscoped.workflow = "settle".into();
        let runs = vec![
            run_at("run-3", "failed", 800),
            foreign,
            run_at("run-2", "completed", 900),
            other_product,
            run(),
            unscoped,
        ];
        let first = history(
            &runs,
            &context(),
            1_000,
            &PageRequest {
                limit: 2,
                after: None,
            },
            &sink,
        )
        .unwrap();
        assert_eq!(first.total, 3);
        assert_eq!(
            first
                .items
                .iter()
                .map(|item| item.run_key.as_str())
                .collect::<Vec<_>>(),
            vec!["run-1", "run-2"]
        );
        let cursor = first.next_cursor.clone().expect("next page cursor");
        assert!(!cursor.contains("run-2"));
        assert!(!cursor.contains("company-1"));
        assert!(!cursor.contains("finance"));
        assert_eq!(sink.seen().len(), 2);
        assert_eq!(sink.seen()[0].run_key, "run-1");
        assert_eq!(sink.seen()[1].run_key, "run-2");
        assert_eq!(sink.seen()[1].sensitivity, Sensitivity::Sensitive);
        let second = history(
            &runs,
            &context(),
            1_000,
            &PageRequest {
                limit: 2,
                after: first.next_cursor.clone(),
            },
            &sink,
        )
        .unwrap();
        assert_eq!(second.total, 3);
        assert_eq!(
            second
                .items
                .iter()
                .map(|item| item.run_key.as_str())
                .collect::<Vec<_>>(),
            vec!["run-3"]
        );
        assert_eq!(second.items[0].status, "failed");
        assert_eq!(second.next_cursor, None);
        assert_eq!(
            sink.seen()
                .iter()
                .map(|audit| audit.run_key.as_str())
                .collect::<Vec<_>>(),
            vec!["run-1", "run-2", "run-3"]
        );
        let shown = format!("{first:?}{second:?}");
        assert!(!shown.contains("lease-token-secret-123456"));
        assert!(!shown.contains("payload-secret"));
        assert!(!shown.contains("step-secret-key"));
        assert!(!shown.contains("run-9"));
        assert!(!shown.contains("run-8"));
        assert!(!shown.contains("run-7"));
    }

    #[test]
    fn history_paginates_same_run_key_across_workflows() {
        let sink = Sink::ok();
        let mut scoped = context();
        scoped.workflows = vec!["approve".into(), "settle".into()];
        let mut settle = run_at("run-1", "running", 900);
        settle.workflow = "settle".into();
        settle.checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"settle","graphRevision":1,"graphSchemaVersion":1},"status":"running","revision":1,"leaseGeneration":1,"currentNode":"b","steps":[{"nodeId":"a","key":"step-secret-key","output":"payload-secret"}],"loops":[],"finishKey":null}"#,
        )
        .unwrap();
        let runs = vec![run_at("run-1", "running", 900), settle, run_at("run-2", "running", 800)];
        assert_ne!(
            cursor_for(&scoped, "approve", "run-1"),
            cursor_for(&scoped, "settle", "run-1")
        );
        let mut seen: Vec<(String, String)> = Vec::new();
        let mut after: Option<String> = None;
        loop {
            let page = history(
                &runs,
                &scoped,
                1_000,
                &PageRequest { limit: 1, after },
                &sink,
            )
            .unwrap();
            assert_eq!(page.total, 3);
            assert_eq!(page.items.len(), 1);
            seen.push((page.items[0].workflow.clone(), page.items[0].run_key.clone()));
            after = page.next_cursor.clone();
            if after.is_none() {
                break;
            }
        }
        assert_eq!(
            seen,
            vec![
                ("settle".to_owned(), "run-1".to_owned()),
                ("approve".to_owned(), "run-1".to_owned()),
                ("approve".to_owned(), "run-2".to_owned()),
            ]
        );
        assert_eq!(sink.seen().len(), 3);
    }

    #[test]
    fn history_denies_cross_company_runs_with_coinciding_workflow() {
        let sink = Sink::ok();
        let mut foreign = run_at("run-9", "running", 999);
        foreign.company = company("company-2");
        let mut foreign_failed = run_at("run-8", "failed", 998);
        foreign_failed.company = company("company-2");
        let page = history(
            &[foreign.clone(), run_at("run-2", "completed", 900), foreign_failed.clone()],
            &context(),
            1_000,
            &PageRequest {
                limit: 10,
                after: None,
            },
            &sink,
        )
        .unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.run_key.as_str())
                .collect::<Vec<_>>(),
            vec!["run-2"]
        );
        assert_eq!(page.next_cursor, None);
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen()[0].run_key, "run-2");
        assert_eq!(sink.seen()[0].sensitivity, Sensitivity::Sensitive);
        let shown = format!("{page:?}");
        assert!(!shown.contains("run-9"));
        assert!(!shown.contains("run-8"));
        assert!(!shown.contains("company-2"));
        assert!(!shown.contains("lease-token-secret-123456"));
        assert!(!shown.contains("payload-secret"));
        assert!(!shown.contains("step-secret-key"));
        let empty = history(
            &[foreign.clone(), foreign_failed],
            &context(),
            1_000,
            &PageRequest {
                limit: 10,
                after: None,
            },
            &sink,
        )
        .unwrap();
        assert_eq!(empty.total, 0);
        assert!(empty.items.is_empty());
        assert_eq!(empty.next_cursor, None);
        assert_eq!(sink.seen().len(), 1);
        let shown = format!("{empty:?}");
        assert!(!shown.contains("run-9"));
        assert!(!shown.contains("run-8"));
        assert!(!shown.contains("company-2"));
        assert!(!shown.contains("lease-token-secret-123456"));
        assert!(!shown.contains("payload-secret"));
        assert!(!shown.contains("step-secret-key"));
        let error = history(
            &[run(), foreign],
            &context(),
            1_000,
            &PageRequest {
                limit: 10,
                after: Some("run-9".into()),
            },
            &sink,
        )
        .unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_INVALID");
        let shown = format!("{error:?}");
        assert!(!shown.contains("run-9"));
        assert!(!shown.contains("company-2"));
        assert!(!shown.contains("lease-token-secret-123456"));
        assert!(!shown.contains("payload-secret"));
        assert!(!shown.contains("step-secret-key"));
        assert_eq!(sink.seen().len(), 1);
    }

    #[test]
    fn history_permission_guard_denies_before_leaking_coinciding_workflows() {
        let sink = Sink::ok();
        let mut foreign = run_at("run-9", "running", 999);
        foreign.company = company("company-2");
        let mut unprivileged = context();
        unprivileged.permissions = vec!["workflow.graph.start".into()];
        let error = history(
            &[run(), foreign],
            &unprivileged,
            1_000,
            &PageRequest {
                limit: 10,
                after: None,
            },
            &sink,
        )
        .unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_DENIED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let shown = format!("{error:?}");
        assert!(!shown.contains("run-1"));
        assert!(!shown.contains("run-9"));
        assert!(!shown.contains("company-1"));
        assert!(!shown.contains("company-2"));
        assert!(!shown.contains("lease-token-secret-123456"));
        assert!(!shown.contains("payload-secret"));
        assert!(!shown.contains("step-secret-key"));
        assert!(sink.seen().is_empty());
        let denied = sink.seen_denied();
        assert_eq!(denied.len(), 1);
        assert_eq!(denied[0].workflow, "approve");
        assert_eq!(denied[0].sensitivity, Sensitivity::Sensitive);
        assert_eq!(denied[0].outcome, AuditOutcome::Denied);
        assert!(!format!("{:?}", denied[0]).contains("run-9"));
    }

    #[test]
    fn history_rejects_bad_pages_expired_and_unprivileged_contexts() {
        let sink = Sink::ok();
        let runs = vec![run()];
        for page in [
            PageRequest {
                limit: 0,
                after: None,
            },
            PageRequest {
                limit: MAX_PAGE_SIZE + 1,
                after: None,
            },
            PageRequest {
                limit: 1,
                after: Some(String::new()),
            },
            PageRequest {
                limit: 1,
                after: Some("bad\tcursor".into()),
            },
            PageRequest {
                limit: 1,
                after: Some("missing".into()),
            },
        ] {
            let error = history(&runs, &context(), 1_000, &page, &sink).unwrap_err();
            assert_eq!(error.code, "GRAPH_MONITOR_INVALID");
            let shown = format!("{error:?}");
            assert!(!shown.contains("lease-token-secret-123456"));
            assert!(!shown.contains("payload-secret"));
            assert!(!shown.contains("step-secret-key"));
        }
        assert_eq!(
            code(history(
                &runs,
                &context(),
                2_000,
                &PageRequest {
                    limit: 1,
                    after: None,
                },
                &sink,
            )),
            "GRAPH_MONITOR_CONTEXT_EXPIRED"
        );
        let mut unprivileged = context();
        unprivileged.permissions = vec!["workflow.graph.start".into()];
        assert_eq!(
            code(history(
                &runs,
                &unprivileged,
                1_000,
                &PageRequest {
                    limit: 1,
                    after: None,
                },
                &sink,
            )),
            "GRAPH_MONITOR_DENIED"
        );
        assert!(sink.seen().is_empty());
    }

    #[test]
    fn history_returns_empty_page_when_nothing_is_scoped() {
        let sink = Sink::ok();
        let page = history(
            &[],
            &context(),
            1_000,
            &PageRequest {
                limit: 10,
                after: None,
            },
            &sink,
        )
        .unwrap();
        assert!(page.items.is_empty());
        assert_eq!(page.next_cursor, None);
        assert_eq!(page.total, 0);
        assert!(sink.seen().is_empty());
    }

    #[test]
    fn denied_reader_cannot_infer_correlation_from_error_or_projection() {
        let sink = Sink::ok();
        let mut unprivileged = context();
        unprivileged.permissions = vec!["workflow.graph.start".into()];
        let mut other = run_at("run-9-secret", "failed", 999);
        other.lease_token = Some("other-lease-secret".into());
        let first = view(&run(), &unprivileged, 1_000, &sink).unwrap_err();
        let second = view(&other, &unprivileged, 1_000, &sink).unwrap_err();
        assert_eq!(first.code, "GRAPH_MONITOR_DENIED");
        assert_eq!(first.kind, FailureKind::Forbidden);
        assert_eq!(format!("{first:?}"), format!("{second:?}"));
        for secret in [
            "run-1",
            "run-9-secret",
            "lease-token-secret-123456",
            "other-lease-secret",
            "payload-secret",
            "step-secret-key",
            "company-1",
        ] {
            assert!(!format!("{first:?}").contains(secret));
            assert!(!format!("{second:?}").contains(secret));
        }
        assert!(sink.seen().is_empty());
        let denied = sink.seen_denied();
        assert_eq!(denied.len(), 2);
        assert_eq!(denied[0], denied[1]);
        assert_eq!(denied[0].actor, "user-1");
        assert_eq!(denied[0].company, company("company-1"));
        assert_eq!(denied[0].product, "finance");
        assert_eq!(denied[0].workflow, "approve");
        assert_eq!(denied[0].sensitivity, Sensitivity::Sensitive);
        assert_eq!(denied[0].outcome, AuditOutcome::Denied);
        assert_eq!(denied[0].outcome.as_str(), "denied");
        assert!(denied[0].audit_required());
        assert_eq!(denied[0].at, 1_000);
        let shown = format!("{:?}", denied[0]);
        for secret in [
            "run-1",
            "run-9-secret",
            "lease-token-secret-123456",
            "other-lease-secret",
            "payload-secret",
            "step-secret-key",
            "running",
            "failed",
        ] {
            assert!(!shown.contains(secret));
        }
        let failing = Sink::failing();
        let masked = view(&run(), &unprivileged, 1_000, &failing).unwrap_err();
        assert_eq!(format!("{masked:?}"), format!("{first:?}"));
        assert_eq!(failing.seen_denied().len(), 1);
        assert!(failing.seen().is_empty());
    }

    #[test]
    fn sensitivity_uses_checkpoint_over_input_status() {
        let sink = Sink::ok();
        let mut downgraded = run();
        downgraded.status = "completed".into();
        assert_eq!(
            code(view(&downgraded, &context(), 1_000, &sink)),
            "GRAPH_MONITOR_SOURCE_INVALID"
        );
        assert!(sink.seen().is_empty());
        assert_eq!(sink.seen_denied().len(), 1);
        let mut relabelled = run();
        relabelled.status = "pending".into();
        let view = view(&relabelled, &context(), 1_000, &sink).unwrap();
        assert_eq!(view.sensitivity, Sensitivity::Sensitive);
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(
            Sensitivity::for_checkpoint(CheckpointStatus::Running, "completed"),
            Sensitivity::Sensitive
        );
        assert_eq!(
            Sensitivity::for_checkpoint(CheckpointStatus::Finished, "completed"),
            Sensitivity::Operational
        );
        assert_eq!(
            Sensitivity::for_checkpoint(CheckpointStatus::Finished, "failed"),
            Sensitivity::Sensitive
        );
        assert_eq!(
            Sensitivity::for_checkpoint(CheckpointStatus::Waiting, "pending"),
            Sensitivity::Operational
        );
    }

    #[test]
    fn granted_sensitive_projection_excludes_correlation_data() {
        let sink = Sink::ok();
        view(&run(), &context(), 1_000, &sink).unwrap();
        let projection = sink.seen()[0].projection();
        assert_eq!(projection.actor, "user-1");
        assert_eq!(projection.company, company("company-1"));
        assert_eq!(projection.product, "finance");
        assert_eq!(projection.workflow, "approve");
        assert_eq!(projection.sensitivity, Sensitivity::Sensitive);
        assert_eq!(projection.outcome, AuditOutcome::Granted);
        assert_eq!(projection.outcome.as_str(), "granted");
        assert!(projection.audit_required());
        assert_eq!(projection.at, 1_000);
        projection.validate().unwrap();
        let shown = format!("{projection:?}");
        for secret in [
            "run-1",
            "running",
            "lease-token-secret-123456",
            "payload-secret",
            "step-secret-key",
        ] {
            assert!(!shown.contains(secret));
        }
        assert!(sink.seen_denied().is_empty());
    }

    #[test]
    fn denied_projection_hides_unapproved_workflow_when_run_id_known() {
        let sink = Sink::ok();
        let mut unapproved = context();
        unapproved.workflows = vec!["settle".into()];
        assert!(unapproved.denied_projection("approve", 1_000).is_none());
        let mut unprivileged = context();
        unprivileged.permissions = vec!["workflow.graph.start".into()];
        let projection = unprivileged
            .denied_projection("approve", 1_000)
            .expect("approved workflow");
        assert_eq!(projection.workflow, "approve");
        assert_eq!(projection.sensitivity, Sensitivity::Sensitive);
        assert_eq!(projection.outcome, AuditOutcome::Denied);
        assert!(projection.audit_required());
        let shown = format!("{projection:?}");
        for secret in [
            "run-1",
            "running",
            "failed",
            "lease-token-secret-123456",
            "payload-secret",
            "step-secret-key",
        ] {
            assert!(!shown.contains(secret));
        }
        let error = view(&run(), &unapproved, 1_000, &sink).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_DENIED");
        let shown = format!("{error:?}");
        for secret in [
            "approve",
            "run-1",
            "lease-token-secret-123456",
            "payload-secret",
            "step-secret-key",
        ] {
            assert!(!shown.contains(secret));
        }
        assert!(sink.seen().is_empty());
        assert!(sink.seen_denied().is_empty());
    }

    #[test]
    fn denied_projection_none_for_anonymous_and_stale_actors() {
        let sink = Sink::ok();
        let mut anonymous = context();
        anonymous.user = String::new();
        assert!(anonymous.denied_projection("approve", 1_000).is_none());
        let mut expired = context();
        expired.expires_at = 500;
        assert!(expired.denied_projection("approve", 1_000).is_none());
        let mut stale = context();
        stale.fresh_until = Some(500);
        assert!(stale.denied_projection("approve", 1_000).is_none());
        assert!(stale.denied_projection("approve", 499).is_some());
        assert_eq!(
            code(view(&run(), &anonymous, 1_000, &sink)),
            "GRAPH_MONITOR_INVALID"
        );
        assert_eq!(
            code(view(&run(), &stale, 1_000, &sink)),
            "GRAPH_MONITOR_CONTEXT_EXPIRED"
        );
        assert!(sink.seen().is_empty());
        assert!(sink.seen_denied().is_empty());
    }

    fn genesis(start: &str) -> GraphRun {
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-0"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"waiting","revision":0,"leaseGeneration":0,"currentNode":"a","steps":[],"loops":[],"finishKey":null}"#,
        )
        .unwrap();
        GraphRun {
            company: company("company-1"),
            product: "finance".into(),
            workflow: "approve".into(),
            run_key: "run-0".into(),
            start_node: start.into(),
            version: 1,
            status: "pending".into(),
            cursor_node: None,
            cursor_seq: 0,
            lease_token: None,
            lease_fence: 0,
            lease_until: None,
            created_at: 900,
            updated_at: 900,
            checkpoint,
        }
    }

    #[test]
    fn view_proves_genesis_start_node_from_checkpoint() {
        let sink = Sink::ok();
        let shown = view(&genesis("a"), &context(), 1_000, &sink).unwrap();
        assert_eq!(shown.start_node, "a");
        assert_eq!(shown.cursor_node, None);
        assert!(shown.steps.is_empty());
        assert_eq!(shown.sensitivity, Sensitivity::Operational);
        assert!(sink.seen().is_empty());
        let error = view(&genesis("foreign-node"), &context(), 1_000, &sink).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_SOURCE_INVALID");
        assert!(!format!("{error:?}").contains("foreign-node"));
        assert!(sink.seen().is_empty());
        assert_eq!(sink.seen_denied().len(), 1);
    }

    #[test]
    fn view_rejects_forged_start_node_on_nonzero_revision() {
        let sink = Sink::ok();
        let shown = view(&run(), &context(), 1_000, &sink).unwrap();
        assert_eq!(shown.start_node, "a");
        for forged in ["forged-node", "forged-current-node"] {
            let mut bad = run();
            bad.start_node = forged.into();
            let error = view(&bad, &context(), 1_000, &sink).unwrap_err();
            assert_eq!(error.code, "GRAPH_MONITOR_SOURCE_INVALID");
            assert!(!format!("{error:?}").contains(forged));
        }
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen_denied().len(), 2);
    }

    #[test]
    fn view_proves_start_node_on_nonzero_revision_without_steps() {
        let sink = Sink::ok();
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"running","revision":1,"leaseGeneration":1,"currentNode":"a","steps":[],"loops":[],"finishKey":null}"#,
        )
        .unwrap();
        let mut acquired = run();
        acquired.checkpoint = checkpoint;
        acquired.cursor_node = Some("a".into());
        let shown = view(&acquired, &context(), 1_000, &sink).unwrap();
        assert_eq!(shown.start_node, "a");
        assert_eq!(shown.cursor_node.as_deref(), Some("a"));
        assert!(shown.steps.is_empty());
        let mut forged = acquired;
        forged.start_node = "foreign-node".into();
        let error = view(&forged, &context(), 1_000, &sink).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_SOURCE_INVALID");
        assert!(!format!("{error:?}").contains("foreign-node"));
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen_denied().len(), 1);
    }

    #[test]
    fn load_scope_match_rejects_each_foreign_row_field() {
        let scope = scope();
        assert!(matches_scope(&run(), &scope));
        let mut foreign = run();
        foreign.company = company("company-2");
        assert!(!matches_scope(&foreign, &scope));
        let mut foreign = run();
        foreign.product = "crm".into();
        assert!(!matches_scope(&foreign, &scope));
        let mut foreign = run();
        foreign.workflow = "settle".into();
        assert!(!matches_scope(&foreign, &scope));
        let mut foreign = run();
        foreign.run_key = "run-9".into();
        assert!(!matches_scope(&foreign, &scope));
    }

    #[test]
    fn oversized_context_vectors_fail_closed_before_run_detail() {
        let sink = Sink::ok();
        let mut wide_permissions = context();
        wide_permissions.permissions =
            (0..MAX_PERMISSIONS).map(|index| format!("permission-{index}")).collect();
        wide_permissions.permissions[0] = READ_PERMISSION.into();
        assert!(authorize(&wide_permissions, &scope(), 1_000).is_ok());
        wide_permissions
            .permissions
            .push("permission-overflow".into());
        assert_eq!(
            code(authorize(&wide_permissions, &scope(), 1_000)),
            "GRAPH_MONITOR_INVALID"
        );
        let error = view(&run(), &wide_permissions, 1_000, &sink).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_INVALID");
        let shown = format!("{error:?}");
        assert!(!shown.contains("lease-token-secret-123456"));
        assert!(!shown.contains("payload-secret"));
        assert!(!shown.contains("step-secret-key"));
        let error = history(
            &[run()],
            &wide_permissions,
            1_000,
            &PageRequest {
                limit: 1,
                after: None,
            },
            &sink,
        )
        .unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_INVALID");
        let mut wide_workflows = context();
        wide_workflows.workflows =
            (0..MAX_WORKFLOWS).map(|index| format!("workflow-{index}")).collect();
        wide_workflows.workflows[0] = "approve".into();
        assert!(authorize(&wide_workflows, &scope(), 1_000).is_ok());
        wide_workflows.workflows.push("workflow-overflow".into());
        assert_eq!(
            code(authorize(&wide_workflows, &scope(), 1_000)),
            "GRAPH_MONITOR_INVALID"
        );
        assert_eq!(
            code(view(&run(), &wide_workflows, 1_000, &sink)),
            "GRAPH_MONITOR_INVALID"
        );
        assert!(wide_workflows.denied_projection("approve", 1_000).is_none());
        assert!(sink.seen().is_empty());
        assert!(sink.seen_denied().is_empty());
    }

    #[test]
    fn denied_error_hides_tenant_scope_permission_and_cursor() {
        let sink = Sink::ok();
        let mut unprivileged = context();
        unprivileged.permissions = vec!["workflow.graph.start".into()];
        let mut foreign = run();
        foreign.company = company("company-2");
        let own = view(&run(), &unprivileged, 1_000, &sink).unwrap_err();
        let other = view(&foreign, &unprivileged, 1_000, &sink).unwrap_err();
        assert_eq!(own.code, "GRAPH_MONITOR_DENIED");
        assert_eq!(own.kind, FailureKind::Forbidden);
        assert_eq!(format!("{own:?}"), format!("{other:?}"));
        for secret in [
            "run-1",
            "company-1",
            "company-2",
            "lease-token-secret-123456",
            "payload-secret",
            "step-secret-key",
        ] {
            assert!(!format!("{own:?}").contains(secret));
            assert!(!format!("{other:?}").contains(secret));
        }
        assert!(sink.seen().is_empty());
        let denied = sink.seen_denied();
        assert_eq!(denied.len(), 2);
        assert_eq!(denied[0], denied[1]);
        let mut other_context = context();
        other_context.company = company("company-2");
        let foreign_cursor = cursor_for(&other_context, "approve", "run-2");
        for after in [Some("run-2".to_owned()), Some(foreign_cursor)] {
            let error = history(
                &[run_at("run-2", "completed", 900)],
                &context(),
                1_000,
                &PageRequest { limit: 10, after },
                &sink,
            )
            .unwrap_err();
            assert_eq!(error.code, "GRAPH_MONITOR_INVALID");
            let shown = format!("{error:?}");
            assert!(!shown.contains("run-2"));
            assert!(!shown.contains("company-2"));
        }
        assert!(sink.seen().is_empty());
        assert_eq!(sink.seen_denied().len(), 2);
    }

    #[test]
    fn source_failures_write_denied_audit_without_nested_payloads() {
        let sink = Sink::ok();
        let mut malformed = run();
        malformed.status = "bogus-status-secret".into();
        let error = view(&malformed, &context(), 1_000, &sink).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_SOURCE_INVALID");
        assert!(!format!("{error:?}").contains("bogus-status-secret"));
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"finished","revision":1,"leaseGeneration":1,"currentNode":null,"steps":[],"loops":[],"finishKey":"finish-key-1"}"#,
        )
        .unwrap();
        let mut finished = run();
        finished.checkpoint = checkpoint;
        finished.status = "completed".into();
        finished.cursor_node = None;
        finished.lease_token = None;
        finished.lease_until = None;
        finished.start_node = "forged-start".into();
        let error = view(&finished, &context(), 1_000, &sink).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_SOURCE_INVALID");
        assert!(!format!("{error:?}").contains("forged-start"));
        assert!(sink.seen().is_empty());
        let denied = sink.seen_denied();
        assert_eq!(denied.len(), 2);
        assert_eq!(denied[0], denied[1]);
        let shown = format!("{:?}", denied[0]);
        for secret in [
            "run-1",
            "bogus-status-secret",
            "forged-start",
            "finish-key-1",
            "lease-token-secret-123456",
            "payload-secret",
            "step-secret-key",
            "running",
            "completed",
        ] {
            assert!(!shown.contains(secret));
        }
    }

    #[test]
    fn nested_failure_details_redacted_from_view_error_and_audit() {
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"running","revision":1,"leaseGeneration":1,"currentNode":"b","steps":[{"nodeId":"a","key":"step-secret-key","output":"failure-detail-secret"}],"loops":[{"version":1,"loopId":"loop-secret-id","iteration":0,"limit":3,"revision":0,"status":"active","lastKey":"loop-secret-key","lastOperation":"advance"}],"finishKey":null}"#,
        )
        .unwrap();
        let mut failed = run();
        failed.checkpoint = checkpoint;
        failed.status = "failed".into();
        let sink = Sink::ok();
        let failed_view = view(&failed, &context(), 1_000, &sink).unwrap();
        assert_eq!(failed_view.status, "failed");
        assert_eq!(failed_view.steps, vec!["a".to_owned()]);
        assert_eq!(failed_view.sensitivity, Sensitivity::Sensitive);
        assert_eq!(sink.seen().len(), 1);
        let mut unprivileged = context();
        unprivileged.permissions = vec!["workflow.graph.start".into()];
        let error = view(&failed, &unprivileged, 1_000, &sink).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_DENIED");
        let denied = sink.seen_denied();
        assert_eq!(denied.len(), 1);
        let shown = format!("{failed_view:?}{}{error:?}{denied:?}", format!("{:?}", sink.seen()));
        for secret in [
            "loop-secret-id",
            "loop-secret-key",
            "failure-detail-secret",
            "step-secret-key",
            "lease-token-secret-123456",
        ] {
            assert!(!shown.contains(secret));
        }
    }

    #[test]
    fn completed_run_with_loop_detail_requires_audit() {
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"finished","revision":1,"leaseGeneration":1,"currentNode":null,"steps":[{"nodeId":"a","key":"step-secret-key","output":"payload-secret"}],"loops":[{"version":1,"loopId":"loop-secret-id","iteration":0,"limit":3,"revision":0,"status":"active","lastKey":"loop-secret-key","lastOperation":"advance"}],"finishKey":"finish-key-secret-1"}"#,
        )
        .unwrap();
        let mut completed = run();
        completed.checkpoint = checkpoint;
        completed.status = "completed".into();
        completed.cursor_node = None;
        completed.lease_token = None;
        completed.lease_until = None;
        let sink = Sink::ok();
        let shown = view(&completed, &context(), 1_000, &sink).unwrap();
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert_eq!(shown.steps, vec!["a".to_owned()]);
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen()[0].sensitivity, Sensitivity::Sensitive);
        let failing = Sink::failing();
        let error = view(&completed, &context(), 1_000, &failing).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_AUDIT_FAILED");
        let text = format!("{shown:?}{error:?}{:?}", sink.seen());
        for secret in [
            "loop-secret-id",
            "loop-secret-key",
            "finish-key-secret-1",
            "payload-secret",
            "step-secret-key",
            "lease-token-secret-123456",
        ] {
            assert!(!text.contains(secret));
        }
    }

    #[test]
    fn sensitivity_matrix_and_resting_lease_gate() {
        assert_eq!(
            Sensitivity::for_checkpoint(CheckpointStatus::Finished, "completed"),
            Sensitivity::Operational
        );
        for status in ["pending", "running", "paused", "failed", "cancelled"] {
            assert_eq!(
                Sensitivity::for_checkpoint(CheckpointStatus::Finished, status),
                Sensitivity::Sensitive
            );
        }
        for status in ["pending", "paused", "cancelled"] {
            assert_eq!(
                Sensitivity::for_checkpoint(CheckpointStatus::Waiting, status),
                Sensitivity::Operational
            );
        }
        for status in ["running", "completed", "failed"] {
            assert_eq!(
                Sensitivity::for_checkpoint(CheckpointStatus::Waiting, status),
                Sensitivity::Sensitive
            );
        }
        for status in ["pending", "running", "paused", "completed", "failed", "cancelled"] {
            assert_eq!(
                Sensitivity::for_checkpoint(CheckpointStatus::Running, status),
                Sensitivity::Sensitive
            );
        }
        let sink = Sink::ok();
        let mut resting = genesis("a");
        resting.status = "paused".into();
        let resting_view = view(&resting, &context(), 1_000, &sink).unwrap();
        assert_eq!(resting_view.sensitivity, Sensitivity::Operational);
        assert!(sink.seen().is_empty());
        let mut leased = genesis("a");
        leased.status = "paused".into();
        leased.lease_token = Some("lease-token-secret-123456".into());
        leased.lease_until = Some(1_500);
        let leased_view = view(&leased, &context(), 1_000, &sink).unwrap();
        assert_eq!(leased_view.sensitivity, Sensitivity::Sensitive);
        assert!(leased_view.lease_held);
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen()[0].sensitivity, Sensitivity::Sensitive);
        let shown = format!("{leased_view:?}{:?}", sink.seen());
        assert!(!shown.contains("lease-token-secret-123456"));
    }

    #[test]
    fn history_sensitive_sink_failure_redacts_error() {
        let sink = Sink::failing();
        let error = history(
            &[run()],
            &context(),
            1_000,
            &PageRequest {
                limit: 10,
                after: None,
            },
            &sink,
        )
        .unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_AUDIT_FAILED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let shown = format!("{error:?}");
        for secret in [
            "run-1",
            "lease-token-secret-123456",
            "payload-secret",
            "step-secret-key",
        ] {
            assert!(!shown.contains(secret));
        }
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen()[0].sensitivity, Sensitivity::Sensitive);
        assert!(sink.seen_denied().is_empty());
    }

    #[test]
    fn view_accepts_store_redacted_lease_without_token() {
        let sink = Sink::ok();
        let mut redacted = run();
        redacted.lease_token = None;
        let shown = view(&redacted, &context(), 1_000, &sink).unwrap();
        assert!(shown.lease_held);
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen()[0].sensitivity, Sensitivity::Sensitive);
        let mut expired = run();
        expired.lease_token = None;
        expired.lease_until = Some(500);
        let shown = view(&expired, &context(), 1_000, &sink).unwrap();
        assert!(!shown.lease_held);
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert_eq!(sink.seen().len(), 2);
        let mut bad_expiry = run();
        bad_expiry.lease_token = None;
        bad_expiry.lease_until = Some(0);
        let error = view(&bad_expiry, &context(), 1_000, &sink).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_SOURCE_INVALID");
        assert_eq!(sink.seen().len(), 2);
        assert_eq!(sink.seen_denied().len(), 1);
        let shown = format!("{shown:?}{error:?}{:?}", sink.seen());
        for secret in [
            "lease-token-secret-123456",
            "payload-secret",
            "step-secret-key",
        ] {
            assert!(!shown.contains(secret));
        }
    }

    #[test]
    fn view_redacted_lease_expiry_blocks_operational_downgrade() {
        let sink = Sink::ok();
        let mut resting = genesis("a");
        resting.status = "paused".into();
        resting.lease_until = Some(1_500);
        let shown = view(&resting, &context(), 1_000, &sink).unwrap();
        assert!(shown.lease_held);
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert_eq!(sink.seen().len(), 1);
        let mut pending = genesis("a");
        pending.lease_until = Some(1_500);
        let shown = view(&pending, &context(), 1_000, &sink).unwrap();
        assert!(shown.lease_held);
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert_eq!(sink.seen().len(), 2);
        let mut finished = run_at("run-1", "completed", 950);
        finished.lease_until = Some(1_500);
        let shown = view(&finished, &context(), 1_000, &sink).unwrap();
        assert!(shown.lease_held);
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert_eq!(sink.seen().len(), 3);
        for audit in sink.seen() {
            assert_eq!(audit.sensitivity, Sensitivity::Sensitive);
        }
        assert!(sink.seen_denied().is_empty());
    }

    #[test]
    fn view_progressed_resting_and_pending_runs_require_audit() {
        let sink = Sink::ok();
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"waiting","revision":2,"leaseGeneration":1,"currentNode":"b","steps":[{"nodeId":"a","key":"step-secret-key","output":"payload-secret"}],"loops":[],"finishKey":null}"#,
        )
        .unwrap();
        let mut progressed = run();
        progressed.checkpoint = checkpoint;
        progressed.status = "paused".into();
        progressed.cursor_seq = 2;
        progressed.lease_token = None;
        progressed.lease_until = None;
        let shown = view(&progressed, &context(), 1_000, &sink).unwrap();
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert_eq!(shown.steps, vec!["a".to_owned()]);
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen()[0].sensitivity, Sensitivity::Sensitive);
        let failing = Sink::failing();
        let error = view(&progressed, &context(), 1_000, &failing).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_AUDIT_FAILED");
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"waiting","revision":1,"leaseGeneration":0,"currentNode":"b","steps":[{"nodeId":"a","key":"step-secret-key","output":"payload-secret"}],"loops":[],"finishKey":null}"#,
        )
        .unwrap();
        let mut pending = run();
        pending.checkpoint = checkpoint;
        pending.status = "pending".into();
        pending.lease_fence = 0;
        pending.lease_token = None;
        pending.lease_until = None;
        let shown = view(&pending, &context(), 1_000, &sink).unwrap();
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert_eq!(sink.seen().len(), 2);
        let mut resting = genesis("a");
        resting.status = "paused".into();
        let shown = view(&resting, &context(), 1_000, &sink).unwrap();
        assert_eq!(shown.sensitivity, Sensitivity::Operational);
        assert_eq!(sink.seen().len(), 2);
        let text = format!("{shown:?}{error:?}{:?}", sink.seen());
        for secret in ["payload-secret", "step-secret-key"] {
            assert!(!text.contains(secret));
        }
    }

    #[test]
    fn completed_run_with_payload_output_requires_audit_and_redacts() {
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"finished","revision":1,"leaseGeneration":1,"currentNode":null,"steps":[{"nodeId":"a","key":"step-secret-key","output":"payload-secret"}],"loops":[],"finishKey":"finish-key-secret-1"}"#,
        )
        .unwrap();
        let mut completed = run();
        completed.checkpoint = checkpoint;
        completed.status = "completed".into();
        completed.cursor_node = None;
        completed.lease_token = None;
        completed.lease_until = None;
        let sink = Sink::ok();
        let shown = view(&completed, &context(), 1_000, &sink).unwrap();
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert_eq!(shown.steps, vec!["a".to_owned()]);
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen()[0].sensitivity, Sensitivity::Sensitive);
        let failing = Sink::failing();
        let error = view(&completed, &context(), 1_000, &failing).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_AUDIT_FAILED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let mut unprivileged = context();
        unprivileged.permissions = vec!["workflow.graph.start".into()];
        let denied_error = view(&completed, &unprivileged, 1_000, &sink).unwrap_err();
        assert_eq!(denied_error.code, "GRAPH_MONITOR_DENIED");
        assert_eq!(denied_error.kind, FailureKind::Forbidden);
        let denied = sink.seen_denied();
        assert_eq!(denied.len(), 1);
        let text = format!(
            "{shown:?}{error:?}{denied_error:?}{:?}{denied:?}",
            sink.seen()
        );
        for secret in [
            "payload-secret",
            "step-secret-key",
            "finish-key-secret-1",
            "lease-token-secret-123456",
        ] {
            assert!(!text.contains(secret));
        }
        let restricted = format!("{denied_error:?}{denied:?}");
        assert!(!restricted.contains("run-1"));
        assert!(!restricted.contains("completed"));
    }

    #[test]
    fn completed_run_with_step_key_requires_audit() {
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"finished","revision":1,"leaseGeneration":1,"currentNode":null,"steps":[{"nodeId":"a","key":"step-secret-key","output":""}],"loops":[],"finishKey":"finish-key-secret-1"}"#,
        )
        .unwrap();
        let mut completed = run();
        completed.checkpoint = checkpoint;
        completed.status = "completed".into();
        completed.cursor_node = None;
        completed.lease_token = None;
        completed.lease_until = None;
        let sink = Sink::ok();
        let shown = view(&completed, &context(), 1_000, &sink).unwrap();
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert_eq!(shown.steps, vec!["a".to_owned()]);
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen()[0].sensitivity, Sensitivity::Sensitive);
        let failing = Sink::failing();
        let error = view(&completed, &context(), 1_000, &failing).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_AUDIT_FAILED");
        let text = format!("{shown:?}{error:?}{:?}", sink.seen());
        for secret in [
            "step-secret-key",
            "finish-key-secret-1",
            "lease-token-secret-123456",
        ] {
            assert!(!text.contains(secret));
        }
    }

    #[test]
    fn load_error_redacts_provider_failure() {
        let provider = load_error(Error::Persistence(
            erpx_platform_runtime_server::public::postgres::PersistenceError::serialization_failure(
                "RAW_PROVIDER_SECRET",
            ),
        ));
        assert_eq!(provider.code, "GRAPH_MONITOR_UNAVAILABLE");
        assert_eq!(provider.kind, FailureKind::Unavailable);
        let shown = format!("{provider:?}");
        assert!(!shown.contains("RAW_PROVIDER_SECRET"));
        assert!(!shown.contains("40001"));
        assert!(!shown.contains("payload-secret"));
        let business = load_error(Error::Business(BusinessError::new(
            FailureKind::InvalidInput,
            "RAW_PROVIDER_SECRET",
            "raw payload-secret failure",
        )));
        assert_eq!(business.code, "GRAPH_MONITOR_SOURCE_INVALID");
        assert_eq!(business.kind, FailureKind::Unavailable);
        let shown = format!("{business:?}");
        assert!(!shown.contains("RAW_PROVIDER_SECRET"));
        assert!(!shown.contains("payload-secret"));
    }

    #[test]
    fn server_permission_denies_despite_copied_permission_until_sealed_grant() {
        let sink = Sink::ok();
        let forged = context();
        assert!(forged.permissions.iter().any(|permission| permission == READ_PERMISSION));
        let error = server_permission(&forged, false, "approve", 1_000, &sink).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_DENIED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(sink.seen().is_empty());
        let denied = sink.seen_denied();
        assert_eq!(denied.len(), 1);
        assert_eq!(denied[0].workflow, "approve");
        assert_eq!(denied[0].outcome, AuditOutcome::Denied);
        assert!(!format!("{error:?}{denied:?}").contains("run-1"));
        assert!(server_permission(&forged, true, "approve", 1_000, &sink).is_ok());
        assert_eq!(sink.seen_denied().len(), 1);
    }

    #[test]
    fn project_sensitive_run_returns_audit_without_secrets() {
        let (shown, audit) = project(&run(), &context(), 1_000).unwrap();
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert!(audit.audit_required());
        let projection = audit.projection();
        assert!(projection.audit_required());
        assert_eq!(projection.outcome, AuditOutcome::Granted);
        assert_eq!(projection.outcome.as_str(), "granted");
        let text = format!("{projection:?}");
        for secret in [
            "run-1",
            "running",
            "lease-token-secret-123456",
            "payload-secret",
            "step-secret-key",
        ] {
            assert!(!text.contains(secret));
        }
        let insert = AUDIT_INSERT;
        for column in [
            "INSERT INTO audit_events",
            "actor_id",
            "assignment_id",
            "record_type",
            "record_id",
            "purpose",
            "authority_json",
        ] {
            assert!(insert.contains(column));
        }
        let shown = format!("{projection:?}{audit:?}");
        assert!(!shown.contains("lease-token-secret-123456"));
        assert!(!shown.contains("payload-secret"));
        assert!(!shown.contains("step-secret-key"));
    }

    #[test]
    fn project_operational_run_skips_durable_audit() {
        let (shown, audit) = project(&genesis("a"), &context(), 1_000).unwrap();
        assert_eq!(shown.sensitivity, Sensitivity::Operational);
        assert!(!audit.audit_required());
        assert!(!audit.projection().audit_required());
    }

    #[test]
    fn project_denied_and_incoherent_keep_typed_errors() {
        let mut foreign = run();
        foreign.company = company("company-2");
        let denied_error = project(&foreign, &context(), 1_000).unwrap_err();
        assert_eq!(denied_error.code, "GRAPH_MONITOR_DENIED");
        assert_eq!(denied_error.kind, FailureKind::Forbidden);
        let mut unprivileged = context();
        unprivileged.permissions = vec!["workflow.graph.start".into()];
        let own = project(&run(), &unprivileged, 1_000).unwrap_err();
        let other = project(&foreign, &unprivileged, 1_000).unwrap_err();
        assert_eq!(format!("{own:?}"), format!("{other:?}"));
        assert!(!format!("{own:?}{other:?}").contains("run-1"));
        assert!(!format!("{own:?}{other:?}").contains("company-2"));
        let sink = Sink::ok();
        assert_eq!(
            code(view(&foreign, &context(), 1_000, &sink)),
            "GRAPH_MONITOR_DENIED"
        );
        assert_eq!(sink.seen_denied().len(), 1);
        assert!(sink.seen().is_empty());
    }

    #[test]
    fn decision_denial_carries_auditable_projection_without_secrets() {
        let mut unprivileged = context();
        unprivileged.permissions = vec!["workflow.graph.start".into()];
        let decision = MonitorDecision::denied(
            &unprivileged,
            "assignment-1",
            "approve",
            1_000,
            denied(),
        );
        let MonitorDecision::Denied {
            error,
            projection,
            assignment,
        } = &decision
        else {
            panic!("denied decision expected");
        };
        assert_eq!(error.code, "GRAPH_MONITOR_DENIED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(assignment, "assignment-1");
        let projection = projection.as_ref().expect("denied projection");
        assert_eq!(projection.actor, "user-1");
        assert_eq!(projection.company, company("company-1"));
        assert_eq!(projection.product, "finance");
        assert_eq!(projection.workflow, "approve");
        assert_eq!(projection.sensitivity, Sensitivity::Sensitive);
        assert_eq!(projection.outcome, AuditOutcome::Denied);
        assert!(projection.audit_required());
        assert_eq!(decision.error().map(|error| error.code), Some(error.code));
        let shown = format!("{decision:?}");
        for secret in [
            "run-1",
            "lease-token-secret-123456",
            "payload-secret",
            "step-secret-key",
            "running",
            "failed",
        ] {
            assert!(!shown.contains(secret));
        }
    }

    #[test]
    fn decision_denial_without_projection_and_granted_carry_no_error() {
        let mut unapproved = context();
        unapproved.workflows = vec!["settle".into()];
        let decision = MonitorDecision::denied(
            &unapproved,
            "assignment-1",
            "approve",
            1_000,
            denied(),
        );
        assert!(matches!(
            decision,
            MonitorDecision::Denied {
                projection: None,
                ..
            }
        ));
        assert_eq!(
            decision.error().map(|error| error.code),
            Some("GRAPH_MONITOR_DENIED")
        );
        let mut stale_ctx = context();
        stale_ctx.expires_at = 500;
        let decision = MonitorDecision::denied(
            &stale_ctx,
            "assignment-1",
            "approve",
            1_000,
            expired(),
        );
        assert!(matches!(
            decision,
            MonitorDecision::Denied {
                projection: None,
                ..
            }
        ));
        assert_eq!(
            decision.error().map(|error| error.code),
            Some("GRAPH_MONITOR_CONTEXT_EXPIRED")
        );
        assert!(MonitorDecision::Granted(None).error().is_none());
        let shown = format!("{decision:?}");
        for secret in ["run-1", "lease-token-secret-123456", "payload-secret"] {
            assert!(!shown.contains(secret));
        }
    }

    #[test]
    fn durable_wrapper_keeps_denied_obligation() {
        assert_eq!(granted(&MonitorDecision::Granted(None)).unwrap(), None);
        let sink = Sink::ok();
        let shown = view(&run(), &context(), 1_000, &sink).unwrap();
        assert_eq!(
            granted(&MonitorDecision::Granted(Some(shown.clone()))).unwrap(),
            Some(shown)
        );
        let mut unprivileged = context();
        unprivileged.permissions = vec!["workflow.graph.start".into()];
        let decision = MonitorDecision::denied(
            &unprivileged,
            "assignment-1",
            "approve",
            1_000,
            denied(),
        );
        let error = granted(&decision).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_DENIED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(
            error.code,
            decision.error().map(|denied| denied.code).unwrap()
        );
        let MonitorDecision::Denied {
            projection,
            assignment,
            ..
        } = &decision
        else {
            panic!("denied decision expected");
        };
        assert!(projection.is_some());
        assert_eq!(assignment, "assignment-1");
        let shown = format!("{error:?}{decision:?}");
        for secret in [
            "run-1",
            "lease-token-secret-123456",
            "payload-secret",
            "step-secret-key",
        ] {
            assert!(!shown.contains(secret));
        }
    }

    #[test]
    fn nested_failure_and_retry_reason_payloads_require_audit_and_redact() {
        let output = r#"{"failure":{"code":"STEP_FAILED","message":"nested-failure-secret"},"retryReason":"retry-reason-secret"}"#;
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"finished","revision":1,"leaseGeneration":1,"currentNode":null,"steps":[{"nodeId":"a","key":"step-secret-key","output":"{\"failure\":{\"code\":\"STEP_FAILED\",\"message\":\"nested-failure-secret\"},\"retryReason\":\"retry-reason-secret\"}"}],"loops":[],"finishKey":"finish-key-secret-1"}"#,
        )
        .unwrap();
        let mut completed = run();
        completed.checkpoint = checkpoint;
        completed.status = "completed".into();
        completed.cursor_node = None;
        completed.lease_token = None;
        completed.lease_until = None;
        let sink = Sink::ok();
        let shown = view(&completed, &context(), 1_000, &sink).unwrap();
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert_eq!(shown.steps, vec!["a".to_owned()]);
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen()[0].sensitivity, Sensitivity::Sensitive);
        let failing = Sink::failing();
        let error = view(&completed, &context(), 1_000, &failing).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_AUDIT_FAILED");
        assert!(has_nested_payload(output));
        assert!(!has_nested_payload(""));
        assert!(!has_nested_payload("null"));
        assert!(!has_nested_payload("{}"));
        let text = format!("{shown:?}{error:?}{:?}", sink.seen());
        for secret in [
            "nested-failure-secret",
            "retry-reason-secret",
            "STEP_FAILED",
            "step-secret-key",
            "finish-key-secret-1",
            "lease-token-secret-123456",
        ] {
            assert!(!text.contains(secret));
        }
        let waiting = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"waiting","revision":1,"leaseGeneration":0,"currentNode":"b","steps":[{"nodeId":"a","key":"step-secret-key","output":"{\"failure\":{\"message\":\"nested-failure-secret\"},\"retryReason\":\"retry-reason-secret\"}"}],"loops":[],"finishKey":null}"#,
        )
        .unwrap();
        for status in ["pending", "paused"] {
            let mut resting = run();
            resting.checkpoint = waiting.clone();
            resting.status = status.into();
            resting.lease_token = None;
            resting.lease_until = None;
            resting.lease_fence = 0;
            let shown = view(&resting, &context(), 1_000, &sink).unwrap();
            assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
            assert_eq!(shown.steps, vec!["a".to_owned()]);
        }
        assert_eq!(sink.seen().len(), 3);
        for audit in sink.seen().iter().skip(1) {
            assert_eq!(audit.sensitivity, Sensitivity::Sensitive);
        }
        let text = format!("{:?}", sink.seen());
        for secret in [
            "nested-failure-secret",
            "retry-reason-secret",
            "step-secret-key",
            "lease-token-secret-123456",
        ] {
            assert!(!text.contains(secret));
        }
    }

    #[test]
    fn pending_run_with_loop_retry_key_requires_audit_and_redacts() {
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-0"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"waiting","revision":1,"leaseGeneration":0,"currentNode":"a","steps":[],"loops":[{"version":1,"loopId":"loop-secret-id","iteration":1,"limit":3,"revision":1,"status":"active","lastKey":"retry-secret-key","lastOperation":"advance"}],"finishKey":null}"#,
        )
        .unwrap();
        let mut pending = genesis("a");
        pending.checkpoint = checkpoint;
        pending.cursor_seq = 1;
        pending.cursor_node = Some("a".into());
        let sink = Sink::ok();
        let shown = view(&pending, &context(), 1_000, &sink).unwrap();
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert!(shown.steps.is_empty());
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen()[0].sensitivity, Sensitivity::Sensitive);
        let failing = Sink::failing();
        let error = view(&pending, &context(), 1_000, &failing).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_AUDIT_FAILED");
        let text = format!("{shown:?}{error:?}{:?}", sink.seen());
        for secret in [
            "retry-secret-key",
            "loop-secret-id",
            "lease-token-secret-123456",
        ] {
            assert!(!text.contains(secret));
        }
    }

    #[test]
    fn nested_approval_and_error_code_payloads_require_audit_and_redact() {
        let output = r#"{"approval":{"approved":true,"approver":"approver-secret","level":2},"errorCode":500,"permissions":"unavailable"}"#;
        assert!(has_nested_payload(output));
        assert!(has_nested_payload(r#"{"error_code":500}"#));
        assert!(has_nested_payload(r#"{"errorMessage":""}"#));
        assert!(has_nested_payload(r#"{"approval":{"permissions":""}}"#));
        assert!(has_nested_payload(r#"{"approved":true}"#));
        assert!(!has_nested_payload(r#"{"approval":null}"#));
        assert!(!has_nested_payload(r#"{"error":null}"#));
        let checkpoint = CheckpointState::parse(
            r#"{"version":1,"scope":{"tenantId":"company-1","runId":"run-1"},"pin":{"graphId":"approve","graphRevision":1,"graphSchemaVersion":1},"status":"finished","revision":1,"leaseGeneration":1,"currentNode":null,"steps":[{"nodeId":"a","key":"step-secret-key","output":"{\"approval\":{\"approved\":true,\"approver\":\"approver-secret\",\"level\":2},\"errorCode\":500,\"permissions\":\"unavailable\"}"}],"loops":[],"finishKey":"finish-key-secret-1"}"#,
        )
        .unwrap();
        let mut completed = run();
        completed.checkpoint = checkpoint;
        completed.status = "completed".into();
        completed.cursor_node = None;
        completed.lease_token = None;
        completed.lease_until = None;
        let sink = Sink::ok();
        let shown = view(&completed, &context(), 1_000, &sink).unwrap();
        assert_eq!(shown.status, "completed");
        assert_eq!(shown.steps, vec!["a".to_owned()]);
        assert_eq!(shown.sensitivity, Sensitivity::Sensitive);
        assert_eq!(sink.seen().len(), 1);
        assert_eq!(sink.seen()[0].sensitivity, Sensitivity::Sensitive);
        let failing = Sink::failing();
        let error = view(&completed, &context(), 1_000, &failing).unwrap_err();
        assert_eq!(error.code, "GRAPH_MONITOR_AUDIT_FAILED");
        let mut unprivileged = context();
        unprivileged.permissions = vec!["workflow.graph.start".into()];
        let denied_error = view(&completed, &unprivileged, 1_000, &sink).unwrap_err();
        assert_eq!(denied_error.code, "GRAPH_MONITOR_DENIED");
        assert_eq!(denied_error.kind, FailureKind::Forbidden);
        let denied = sink.seen_denied();
        assert_eq!(denied.len(), 1);
        let text = format!(
            "{shown:?}{error:?}{denied_error:?}{:?}{denied:?}",
            sink.seen()
        );
        for secret in [
            "approver-secret",
            "errorCode",
            "500",
            "step-secret-key",
            "finish-key-secret-1",
            "lease-token-secret-123456",
        ] {
            assert!(!text.contains(secret));
        }
        let restricted = format!("{denied_error:?}{denied:?}");
        assert!(!restricted.contains("run-1"));
        assert!(!restricted.contains("completed"));
        assert!(!restricted.contains("approver-secret"));
    }
}
