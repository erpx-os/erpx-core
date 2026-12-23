use super::graph_run_postgres::GraphRunScope;
use crate::domain::default_workflow::MAX_VERSION;
use crate::domain::graph_approval::{ApprovalState, MAX_ID_CHARS};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};

type Error = PgTransactionError<BusinessError>;

const RUN_FOR_UPDATE: &str = "SELECT status,version FROM workflow_graph_runs \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 FOR UPDATE";
const APPROVAL_FOR_UPDATE: &str = "SELECT company_id,product,workflow,run_key,node_id,iteration,graph_version,revision,state \
 FROM workflow_graph_approvals WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND node_id=$5 AND iteration=$6 FOR UPDATE";
const INSERT_APPROVAL: &str = "INSERT INTO workflow_graph_approvals(company_id,product,workflow,run_key,node_id,iteration,graph_version,revision,state) \
 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) \
 ON CONFLICT(company_id,product,workflow,run_key,node_id,iteration) DO NOTHING RETURNING node_id";
const UPDATE_APPROVAL: &str = "UPDATE workflow_graph_approvals SET graph_version=$7,revision=$8,state=$9 \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND run_key=$4 AND node_id=$5 AND iteration=$6 \
 AND graph_version=$10 AND revision=$11 AND state=$12 RETURNING node_id";

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_INVALID",
        "A scoped pending approval with a valid node, iteration, pin, and revision is required.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_SCOPE_MISMATCH",
        "Provide a decision for this tenant, run, node, and iteration.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_APPROVAL_REVISION_CONFLICT",
        "Reload the approval state and retry the decision.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_APPROVAL_NOT_FOUND",
        "The graph approval does not exist in this scope.",
    )
}

fn run_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_APPROVAL_RUN_NOT_FOUND",
        "The graph run does not exist in this scope.",
    )
}

fn run_terminal() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_RUN_TERMINATED",
        "The graph run has already finished; no approval can be suspended for it.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_APPROVAL_SOURCE_INVALID",
        "The stored graph approval is invalid.",
    )
}

fn valid_node(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn valid_version(version: i64) -> bool {
    (1..=MAX_VERSION).contains(&version)
}

fn pin_version(state: &ApprovalState) -> Option<i64> {
    i64::try_from(state.pin().graph_revision())
        .ok()
        .filter(|version| valid_version(*version))
}

fn revision_of(state: &ApprovalState) -> Option<i64> {
    i64::try_from(state.revision())
        .ok()
        .filter(|revision| (0..=MAX_VERSION).contains(revision))
}

fn is_terminal_run(status: &str) -> bool {
    matches!(status, "completed" | "failed" | "cancelled")
}

fn is_active_run(status: &str) -> bool {
    matches!(status, "pending" | "running" | "paused")
}

fn require_transaction(connection: &PgConnection) -> Result<(), Error> {
    if connection.is_in_transaction() {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "GRAPH_APPROVAL_TRANSACTION_REQUIRED",
            "A caller transaction is required.",
        )
        .into())
    }
}

fn encode(state: &ApprovalState) -> Result<Value, Error> {
    let encoded = state.encode()?;
    serde_json::from_str(&encoded).map_err(|_| source_invalid().into())
}

fn scope_matches(scope: &GraphRunScope, state: &ApprovalState) -> bool {
    let approval = state.scope();
    approval.tenant_id() == scope.company.as_str()
        && approval.run_id() == scope.run_key
        && state.pin().graph_id() == scope.workflow
        && valid_node(approval.node_id())
        && pin_version(state).is_some()
        && revision_of(state).is_some()
}

fn pending_ok(scope: &GraphRunScope, state: &ApprovalState) -> bool {
    state.is_pending() && state.revision() == 0 && scope_matches(scope, state)
}

fn decision_transition_ok(prior: &ApprovalState, decided: &ApprovalState) -> bool {
    prior.is_pending()
        && decided.is_decided()
        && prior
            .revision()
            .checked_add(1)
            .is_some_and(|next| decided.revision() == next)
        && prior.scope() == decided.scope()
        && prior.pin() == decided.pin()
        && prior.approver_user_id() == decided.approver_user_id()
        && prior.approver_pool() == decided.approver_pool()
        && prior.requester_user_id() == decided.requester_user_id()
        && prior.assignee_user_id() == decided.assignee_user_id()
        && prior.phase() == decided.phase()
        && prior.suspended_at() == decided.suspended_at()
        && prior.expires_at() == decided.expires_at()
        && checkpoints_match(prior, decided)
}

fn checkpoints_match(prior: &ApprovalState, decided: &ApprovalState) -> bool {
    match (encode(prior), encode(decided)) {
        (Ok(prior), Ok(decided)) => prior.get("checkpoint") == decided.get("checkpoint"),
        _ => false,
    }
}

fn decision_replay_ok(prior: &ApprovalState, decided: &ApprovalState) -> bool {
    (prior == decided && decided.is_decided()) || decision_transition_ok(prior, decided)
}

fn decision_replay(stored: &ApprovalState, prior: &ApprovalState, decided: &ApprovalState) -> bool {
    stored == decided && decision_replay_ok(prior, decided)
}

struct StoredRun {
    status: String,
    version: i64,
}

async fn fetch_run(
    connection: &mut PgConnection,
    scope: &GraphRunScope,
) -> Result<Option<StoredRun>, Error> {
    let row = sqlx::query(RUN_FOR_UPDATE)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let status: String = row.try_get("status")?;
    let version: i64 = row.try_get("version")?;
    if (!is_active_run(&status) && !is_terminal_run(&status)) || !valid_version(version) {
        return Err(source_invalid().into());
    }
    Ok(Some(StoredRun { status, version }))
}

fn state_from_row(
    row: &PgRow,
    scope: &GraphRunScope,
    node_id: &str,
    iteration: u32,
) -> Result<ApprovalState, Error> {
    let company: String = row.try_get("company_id")?;
    let product: String = row.try_get("product")?;
    let workflow: String = row.try_get("workflow")?;
    let run_key: String = row.try_get("run_key")?;
    let stored_node: String = row.try_get("node_id")?;
    let stored_iteration: i64 = row.try_get("iteration")?;
    let graph_version: i64 = row.try_get("graph_version")?;
    let revision: i64 = row.try_get("revision")?;
    let state_value: Value = row.try_get("state")?;
    let state = ApprovalState::parse(&state_value.to_string()).map_err(|_| source_invalid())?;
    let coherent = company == scope.company.as_str()
        && product == scope.product
        && workflow == scope.workflow
        && run_key == scope.run_key
        && stored_node == node_id
        && stored_iteration == i64::from(iteration)
        && valid_version(graph_version)
        && pin_version(&state) == Some(graph_version)
        && revision_of(&state) == Some(revision)
        && state.scope().tenant_id() == scope.company.as_str()
        && state.scope().run_id() == scope.run_key
        && state.scope().node_id() == node_id
        && state.scope().iteration() == iteration
        && state.pin().graph_id() == scope.workflow
        && scope_matches(scope, &state);
    if !coherent {
        return Err(source_invalid().into());
    }
    Ok(state)
}

async fn fetch_locked(
    connection: &mut PgConnection,
    scope: &GraphRunScope,
    node_id: &str,
    iteration: u32,
) -> Result<Option<ApprovalState>, Error> {
    let row = sqlx::query(APPROVAL_FOR_UPDATE)
        .bind(scope.company.as_str())
        .bind(&scope.product)
        .bind(&scope.workflow)
        .bind(&scope.run_key)
        .bind(node_id)
        .bind(i64::from(iteration))
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(state_from_row(&row, scope, node_id, iteration)?))
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgGraphApprovalStore;

impl PgGraphApprovalStore {
    pub const fn new() -> Self {
        Self
    }

    pub async fn load_locked(
        &self,
        connection: &mut PgConnection,
        scope: &GraphRunScope,
        node_id: &str,
        iteration: u32,
    ) -> Result<Option<ApprovalState>, Error> {
        require_transaction(connection)?;
        scope.validate()?;
        if !valid_node(node_id) {
            return Err(invalid().into());
        }
        let Some(run) = fetch_run(connection, scope).await? else {
            return Ok(None);
        };
        let Some(state) = fetch_locked(connection, scope, node_id, iteration).await? else {
            return Ok(None);
        };
        if pin_version(&state) != Some(run.version) {
            return Err(conflict().into());
        }
        Ok(Some(state))
    }

    pub async fn insert_pending(
        &self,
        connection: &mut PgConnection,
        scope: &GraphRunScope,
        state: &ApprovalState,
    ) -> Result<(), Error> {
        require_transaction(connection)?;
        scope.validate()?;
        state.resume()?;
        if !pending_ok(scope, state) {
            return Err(invalid().into());
        }
        let run = fetch_run(connection, scope)
            .await?
            .ok_or_else(|| run_not_found())?;
        let existing = fetch_locked(
            connection,
            scope,
            state.scope().node_id(),
            state.scope().iteration(),
        )
        .await?;
        if existing.as_ref() == Some(state) {
            return Ok(());
        }
        if is_terminal_run(&run.status) {
            return Err(run_terminal().into());
        }
        if run.version != pin_version(state).ok_or_else(|| source_invalid())? {
            return Err(conflict().into());
        }
        let inserted = sqlx::query(INSERT_APPROVAL)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .bind(state.scope().node_id())
            .bind(i64::from(state.scope().iteration()))
            .bind(pin_version(state).ok_or_else(source_invalid)?)
            .bind(revision_of(state).ok_or_else(source_invalid)?)
            .bind(encode(state)?)
            .fetch_optional(&mut *connection)
            .await?;
        if inserted.is_some() {
            return Ok(());
        }
        match fetch_locked(
            connection,
            scope,
            state.scope().node_id(),
            state.scope().iteration(),
        )
        .await?
        {
            Some(existing) if existing == *state => Ok(()),
            _ => Err(conflict().into()),
        }
    }

    pub async fn record_decision(
        &self,
        connection: &mut PgConnection,
        scope: &GraphRunScope,
        prior: &ApprovalState,
        decided: &ApprovalState,
    ) -> Result<(), Error> {
        require_transaction(connection)?;
        scope.validate()?;
        prior.resume()?;
        decided.resume()?;
        if !scope_matches(scope, prior) || !scope_matches(scope, decided) {
            return Err(scope_mismatch().into());
        }
        if prior.scope() != decided.scope() || prior.pin() != decided.pin() {
            return Err(scope_mismatch().into());
        }
        let run = fetch_run(connection, scope)
            .await?
            .ok_or_else(|| run_not_found())?;
        let stored = fetch_locked(
            connection,
            scope,
            decided.scope().node_id(),
            decided.scope().iteration(),
        )
        .await?
        .ok_or_else(|| not_found())?;
        if decision_replay(&stored, prior, decided) {
            return Ok(());
        }
        if is_terminal_run(&run.status) {
            return Err(run_terminal().into());
        }
        if run.version != pin_version(decided).ok_or_else(|| source_invalid())? {
            return Err(conflict().into());
        }
        if stored != *prior {
            return Err(conflict().into());
        }
        if !decision_transition_ok(prior, decided) {
            return Err(invalid().into());
        }
        let updated = sqlx::query(UPDATE_APPROVAL)
            .bind(scope.company.as_str())
            .bind(&scope.product)
            .bind(&scope.workflow)
            .bind(&scope.run_key)
            .bind(decided.scope().node_id())
            .bind(i64::from(decided.scope().iteration()))
            .bind(pin_version(decided).ok_or_else(source_invalid)?)
            .bind(revision_of(decided).ok_or_else(source_invalid)?)
            .bind(encode(decided)?)
            .bind(pin_version(prior).ok_or_else(source_invalid)?)
            .bind(revision_of(prior).ok_or_else(source_invalid)?)
            .bind(encode(prior)?)
            .fetch_optional(&mut *connection)
            .await?;
        if updated.is_some() {
            Ok(())
        } else {
            Err(conflict().into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_approval::{
        ApprovalDecideArgs, ApprovalDecision, ApprovalScope, EnterArgs, named_authority,
    };
    use crate::domain::graph_checkpoint::{CheckpointScope, CheckpointState, GraphPin};
    use crate::domain::graph_document::{EdgeKind, GraphDocument, GraphEdge, GraphNode, NodeKind};
    use erpx_platform_shared_server::public::CompanyId;

    fn document() -> GraphDocument {
        GraphDocument::new(
            vec![
                GraphNode {
                    id: "s".into(),
                    kind: NodeKind::Start,
                    label: None,
                    config: None,
                },
                GraphNode {
                    id: "a".into(),
                    kind: NodeKind::Approval,
                    label: None,
                    config: None,
                },
                GraphNode {
                    id: "e".into(),
                    kind: NodeKind::End,
                    label: None,
                    config: None,
                },
            ],
            vec![
                GraphEdge {
                    id: "e1".into(),
                    from: "s".into(),
                    to: "a".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
                GraphEdge {
                    id: "e2".into(),
                    from: "a".into(),
                    to: "e".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
            ],
        )
        .unwrap()
    }

    fn run_scope() -> GraphRunScope {
        GraphRunScope {
            company: CompanyId::new("tenant-1".to_owned()).unwrap(),
            product: "prod".to_owned(),
            workflow: "graph-1".to_owned(),
            run_key: "run-1".to_owned(),
        }
    }

    fn waiting() -> CheckpointState {
        CheckpointState::new(
            CheckpointScope::new("tenant-1", "run-1").unwrap(),
            GraphPin::from_document("graph-1", 7, &document()).unwrap(),
            "a",
        )
        .unwrap()
    }

    fn enter(iteration: u32) -> ApprovalState {
        ApprovalState::enter(EnterArgs {
            scope: ApprovalScope::new("tenant-1", "run-1", "a", iteration).unwrap(),
            checkpoint: &waiting(),
            approver_user_id: "approver-1",
            approver_pool: &["pool-1"],
            requester_user_id: "requester-1",
            assignee_user_id: Some("assignee-1"),
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap()
    }

    fn decided(state: &ApprovalState) -> ApprovalState {
        let authority = named_authority(
            "approver-1",
            state.approver_user_id(),
            state.approver_pool(),
            state.requester_user_id(),
            state.assignee_user_id(),
            state.phase(),
        );
        state
            .decide(ApprovalDecideArgs {
                expected_revision: state.revision(),
                scope: state.scope(),
                decider_user_id: "approver-1",
                authority: &authority,
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap()
    }

    #[test]
    fn pending_ok_requires_pending_revision_zero_and_run_scope() {
        let scope = run_scope();
        let suspended = enter(0);
        assert!(pending_ok(&scope, &suspended));
        assert!(!pending_ok(&scope, &decided(&suspended)));
        let foreign = GraphRunScope {
            workflow: "graph-2".to_owned(),
            ..scope.clone()
        };
        assert!(!pending_ok(&foreign, &suspended));
        assert_eq!(pin_version(&suspended), Some(7));
        assert_eq!(revision_of(&suspended), Some(0));
    }

    #[test]
    fn decision_transition_accepts_only_pending_to_decided_same_scope() {
        let suspended = enter(0);
        let done = decided(&suspended);
        assert!(decision_transition_ok(&suspended, &done));
        assert!(!decision_transition_ok(&suspended, &suspended));
        assert!(!decision_transition_ok(&done, &done));
        let foreign_done = decided(&enter(1));
        assert!(!decision_transition_ok(&suspended, &foreign_done));
        let mut tampered = encode(&suspended).unwrap();
        tampered["checkpoint"]["leaseGeneration"] = serde_json::json!(5);
        let tampered_pending = ApprovalState::parse(&tampered.to_string()).unwrap();
        assert!(!decision_transition_ok(
            &suspended,
            &decided(&tampered_pending)
        ));
    }

    #[test]
    fn decision_replay_requires_exact_prior_or_decided_identity() {
        let suspended = enter(0);
        let done = decided(&suspended);
        assert!(decision_replay_ok(&suspended, &done));
        assert!(decision_replay_ok(&done, &done));
        assert!(!decision_replay_ok(&suspended, &suspended));
        let mut tampered = encode(&suspended).unwrap();
        tampered["checkpoint"]["leaseGeneration"] = serde_json::json!(5);
        let tampered_pending = ApprovalState::parse(&tampered.to_string()).unwrap();
        assert!(!decision_replay_ok(&tampered_pending, &done));
    }

    #[test]
    fn decision_replay_needs_exact_stored_decided() {
        let suspended = enter(0);
        let done = decided(&suspended);
        assert!(decision_replay(&done, &suspended, &done));
        assert!(decision_replay(&done, &done, &done));
        assert!(!decision_replay(&suspended, &suspended, &done));
        assert!(!decision_replay(&suspended, &suspended, &suspended));
        let mut tampered = encode(&suspended).unwrap();
        tampered["checkpoint"]["leaseGeneration"] = serde_json::json!(5);
        let tampered_pending = ApprovalState::parse(&tampered.to_string()).unwrap();
        assert!(!decision_replay(&done, &tampered_pending, &done));
    }

    #[test]
    fn encode_round_trips_through_domain_parse() {
        let suspended = enter(0);
        let value = encode(&suspended).unwrap();
        let parsed = ApprovalState::parse(&value.to_string()).unwrap();
        assert_eq!(parsed, suspended);
    }

    #[test]
    fn valid_node_enforces_domain_bounds() {
        assert!(valid_node("a"));
        assert!(!valid_node(""));
        assert!(!valid_node("a b"));
        assert!(!valid_node(&"a".repeat(129)));
    }

    #[test]
    fn sql_locks_rows_and_cas_on_revision_and_state() {
        assert!(RUN_FOR_UPDATE.contains("FOR UPDATE"));
        assert!(APPROVAL_FOR_UPDATE.contains("FOR UPDATE"));
        assert!(
            INSERT_APPROVAL
                .contains("ON CONFLICT(company_id,product,workflow,run_key,node_id,iteration)")
        );
        assert!(UPDATE_APPROVAL.contains("revision=$11"));
        assert!(UPDATE_APPROVAL.contains("state=$12"));
        assert!(UPDATE_APPROVAL.contains("graph_version=$10"));
    }
}
