use super::graph_checkpoint::{
    CheckpointScope, CheckpointState, CheckpointStatus, GraphPin, StepArgs,
    MAX_BYTES as CHECKPOINT_MAX_BYTES,
};
use super::graph_document::SCHEMA_VERSION as GRAPH_SCHEMA_VERSION;
use super::task_decision::{MAX_REASON, TaskDecisionAuthority};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 2;
pub const MAX_BYTES: usize = CHECKPOINT_MAX_BYTES + 64 * 1024;
const LEGACY_SCHEMA_VERSION: u32 = 1;
pub const MAX_ID_CHARS: usize = 128;
pub const MAX_APPROVERS: usize = 64;

fn invalid_input() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_INPUT_INVALID",
        "Provide a valid tenant, run, node, approver, requester, phase, and expiry window.",
    )
}

fn unsupported() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_VERSION_UNSUPPORTED",
        "Provide a supported graph schema version.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_APPROVAL_REVISION_CONFLICT",
        "Reload the approval state and retry the decision.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_SCOPE_MISMATCH",
        "Provide a decision for this tenant, run, node, and iteration.",
    )
}

fn pin_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_PIN_MISMATCH",
        "Provide the checkpoint pinned by this suspended approval.",
    )
}

fn not_current() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_APPROVAL_NOT_CURRENT_APPROVER",
        "Only the named approver of the current approval can decide.",
    )
}

fn self_decision() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_APPROVAL_SELF_DECISION",
        "This approval would be a self-approval.",
    )
}

fn expired() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_EXPIRED",
        "The approval window has closed; reload before deciding.",
    )
}

fn terminated() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_TERMINATED",
        "The approval has already been decided.",
    )
}

fn not_decided() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_NOT_DECIDED",
        "Approve the suspended approval before resuming the checkpoint.",
    )
}

fn overflow() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_OVERFLOW",
        "The approval revision cannot advance further.",
    )
}

fn corrupt() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_APPROVAL_STATE_INVALID",
        "Provide a valid persisted approval state.",
    )
}

fn reason_required() -> BusinessError {
    BusinessError::invalid(
        "REASON_REQUIRED",
        "Explain why this work is being rejected.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn valid_note(value: &str) -> bool {
    value.chars().count() <= MAX_REASON && !value.contains('\0')
}

fn valid_phase(value: &str) -> bool {
    matches!(value, "start" | "completion")
}

fn same_activation_loops(candidate: &CheckpointState, embedded: &CheckpointState) -> bool {
    embedded
        .loops()
        .iter()
        .all(|entry| candidate.loops().contains(entry))
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ApprovalScope {
    tenant_id: String,
    run_id: String,
    node_id: String,
    iteration: u32,
}

impl ApprovalScope {
    pub fn new(
        tenant_id: &str,
        run_id: &str,
        node_id: &str,
        iteration: u32,
    ) -> Result<Self, BusinessError> {
        if !valid_id(tenant_id) || !valid_id(run_id) || !valid_id(node_id) {
            return Err(invalid_input());
        }
        Ok(Self {
            tenant_id: tenant_id.to_owned(),
            run_id: run_id.to_owned(),
            node_id: node_id.to_owned(),
            iteration,
        })
    }

    pub fn tenant_id(&self) -> &str {
        &self.tenant_id
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn iteration(&self) -> u32 {
        self.iteration
    }

    fn validate(&self) -> bool {
        valid_id(&self.tenant_id) && valid_id(&self.run_id) && valid_id(&self.node_id)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Rejected,
    Expired,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ApprovalDecision {
    Approve,
    Reject,
}

impl ApprovalDecision {
    pub fn approve(&self) -> bool {
        matches!(self, Self::Approve)
    }
}

pub fn named_authority(
    decider: &str,
    approver: &str,
    pool: &[String],
    requester: &str,
    assignee: Option<&str>,
    phase: &str,
) -> TaskDecisionAuthority {
    let eligible = decider == approver || pool.iter().any(|id| id == decider);
    if !eligible {
        return TaskDecisionAuthority {
            can_decide: false,
            blocked_reason: Some("Only the named approver of the current step can decide.".into()),
        };
    }
    if assignee == Some(decider) {
        return TaskDecisionAuthority {
            can_decide: false,
            blocked_reason: Some("This approval would be a self-approval.".into()),
        };
    }
    if phase != "completion" && decider == requester {
        return TaskDecisionAuthority {
            can_decide: false,
            blocked_reason: Some("This approval would be a self-approval.".into()),
        };
    }
    TaskDecisionAuthority {
        can_decide: true,
        blocked_reason: None,
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawApprovalState")]
pub struct ApprovalState {
    version: u32,
    scope: ApprovalScope,
    pin: GraphPin,
    checkpoint: CheckpointState,
    approver_user_id: String,
    approver_pool: Vec<String>,
    requester_user_id: String,
    assignee_user_id: Option<String>,
    phase: String,
    status: ApprovalStatus,
    revision: u64,
    suspended_at: i64,
    expires_at: i64,
    decision: Option<ApprovalDecision>,
    decided_by: Option<String>,
    decision_key: Option<String>,
    decided_at: Option<i64>,
    note: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawApprovalState {
    version: u32,
    scope: ApprovalScope,
    pin: GraphPin,
    #[serde(default)]
    checkpoint: Option<CheckpointState>,
    approver_user_id: String,
    approver_pool: Vec<String>,
    requester_user_id: String,
    assignee_user_id: Option<String>,
    phase: String,
    status: ApprovalStatus,
    revision: u64,
    suspended_at: i64,
    expires_at: i64,
    decision: Option<ApprovalDecision>,
    decided_by: Option<String>,
    decision_key: Option<String>,
    decided_at: Option<i64>,
    note: Option<String>,
}

fn from_raw(
    raw: RawApprovalState,
    supplied: Option<&CheckpointState>,
) -> Result<ApprovalState, BusinessError> {
    let checkpoint = if raw.version == SCHEMA_VERSION {
        match (&raw.checkpoint, supplied) {
            (Some(checkpoint), None) => checkpoint.clone(),
            (Some(checkpoint), Some(item)) if checkpoint == item => checkpoint.clone(),
            (Some(_), Some(_)) => return Err(corrupt()),
            (None, Some(item)) => item.clone(),
            (None, None) => return Err(corrupt()),
        }
    } else if raw.version == LEGACY_SCHEMA_VERSION {
        match (&raw.checkpoint, supplied) {
            (_, None) => return Err(unsupported()),
            (Some(checkpoint), Some(item)) if checkpoint == item => item.clone(),
            (Some(_), Some(_)) => return Err(corrupt()),
            (None, Some(item)) => item.clone(),
        }
    } else {
        return Err(unsupported());
    };
    let mut approver_pool = raw.approver_pool;
    approver_pool.sort();
    let state = ApprovalState {
        version: SCHEMA_VERSION,
        scope: raw.scope,
        pin: raw.pin,
        checkpoint,
        approver_user_id: raw.approver_user_id,
        approver_pool,
        requester_user_id: raw.requester_user_id,
        assignee_user_id: raw.assignee_user_id,
        phase: raw.phase,
        status: raw.status,
        revision: raw.revision,
        suspended_at: raw.suspended_at,
        expires_at: raw.expires_at,
        decision: raw.decision,
        decided_by: raw.decided_by,
        decision_key: raw.decision_key,
        decided_at: raw.decided_at,
        note: raw.note,
    };
    state.resume()
}

impl TryFrom<RawApprovalState> for ApprovalState {
    type Error = BusinessError;

    fn try_from(raw: RawApprovalState) -> Result<Self, BusinessError> {
        from_raw(raw, None)
    }
}

pub struct EnterArgs<'a> {
    pub scope: ApprovalScope,
    pub checkpoint: &'a CheckpointState,
    pub approver_user_id: &'a str,
    pub approver_pool: &'a [&'a str],
    pub requester_user_id: &'a str,
    pub assignee_user_id: Option<&'a str>,
    pub phase: &'a str,
    pub suspended_at: i64,
    pub expires_at: i64,
}

pub struct ApprovalDecideArgs<'a> {
    pub expected_revision: u64,
    pub scope: &'a ApprovalScope,
    pub decider_user_id: &'a str,
    pub authority: &'a TaskDecisionAuthority,
    pub action: ApprovalDecision,
    pub note: &'a str,
    pub key: &'a str,
    pub now: i64,
}

impl ApprovalState {
    pub fn enter(args: EnterArgs<'_>) -> Result<Self, BusinessError> {
        let EnterArgs {
            scope,
            checkpoint,
            approver_user_id,
            approver_pool,
            requester_user_id,
            assignee_user_id,
            phase,
            suspended_at,
            expires_at,
        } = args;
        if !scope.validate()
            || !valid_id(approver_user_id)
            || !valid_id(requester_user_id)
            || assignee_user_id.is_some_and(|id| !valid_id(id))
            || !valid_phase(phase)
            || expires_at <= suspended_at
            || approver_pool.len() > MAX_APPROVERS
            || approver_pool.iter().any(|id| !valid_id(id))
        {
            return Err(invalid_input());
        }
        let mut pool: Vec<String> = approver_pool.iter().map(|id| (*id).to_owned()).collect();
        pool.sort();
        if pool.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(invalid_input());
        }
        let state = Self {
            version: SCHEMA_VERSION,
            scope,
            pin: checkpoint.pin().clone(),
            checkpoint: checkpoint.clone(),
            approver_user_id: approver_user_id.to_owned(),
            approver_pool: pool,
            requester_user_id: requester_user_id.to_owned(),
            assignee_user_id: assignee_user_id.map(str::to_owned),
            phase: phase.to_owned(),
            status: ApprovalStatus::Pending,
            revision: 0,
            suspended_at,
            expires_at,
            decision: None,
            decided_by: None,
            decision_key: None,
            decided_at: None,
            note: None,
        };
        state.verify_checkpoint(checkpoint)?;
        state.validate()?;
        Ok(state)
    }

    pub fn parse(json: &str) -> Result<Self, BusinessError> {
        if json.len() > MAX_BYTES {
            return Err(corrupt());
        }
        let raw: RawApprovalState = serde_json::from_str(json).map_err(|_| corrupt())?;
        Self::try_from(raw)
    }

    pub fn parse_with_checkpoint(
        json: &str,
        checkpoint: &CheckpointState,
    ) -> Result<Self, BusinessError> {
        if json.len() > MAX_BYTES {
            return Err(corrupt());
        }
        let raw: RawApprovalState = serde_json::from_str(json).map_err(|_| corrupt())?;
        from_raw(raw, Some(checkpoint))
    }

    pub fn encode(&self) -> Result<String, BusinessError> {
        self.validate()?;
        let encoded = serde_json::to_string(self).map_err(|_| corrupt())?;
        if encoded.len() > MAX_BYTES {
            return Err(corrupt());
        }
        Ok(encoded)
    }

    pub fn resume(&self) -> Result<Self, BusinessError> {
        self.validate()?;
        Ok(self.clone())
    }

    pub fn resume_at(&self, now: i64) -> Result<Self, BusinessError> {
        let mut next = self.resume()?;
        if next.status == ApprovalStatus::Pending && now >= next.expires_at {
            next.status = ApprovalStatus::Expired;
        }
        Ok(next)
    }

    fn recorded_approval(&self) -> bool {
        let pin_ok = valid_id(self.pin.graph_id())
            && self.pin.graph_schema_version() == GRAPH_SCHEMA_VERSION;
        let pool_ok = self.approver_pool.len() <= MAX_APPROVERS
            && self.approver_pool.iter().all(|id| valid_id(id))
            && self.approver_pool.windows(2).all(|pair| pair[0] < pair[1]);
        let activation_ok = self.checkpoint.pin() == &self.pin
            && self.checkpoint.scope().tenant_id() == self.scope.tenant_id()
            && self.checkpoint.scope().run_id() == self.scope.run_id()
            && self.checkpoint.current_node() == Some(self.scope.node_id())
            && !self.checkpoint.is_finished()
            && !self.checkpoint.is_completed(self.scope.node_id());
        let self_decision_ok = self.decided_by.as_deref().is_some_and(|id| {
            self.assignee_user_id.as_deref() != Some(id)
                && (id != self.requester_user_id || self.phase == "completion")
        });
        self.version == SCHEMA_VERSION
            && self.status == ApprovalStatus::Approved
            && self.decision == Some(ApprovalDecision::Approve)
            && self_decision_ok
            && self.decided_by.as_deref().is_some_and(valid_id)
            && self.decision_key.as_deref().is_some_and(valid_id)
            && self
                .decided_at
                .is_some_and(|at| at >= self.suspended_at && at < self.expires_at)
            && self.note.as_deref().is_none_or(valid_note)
            && self.scope.validate()
            && pin_ok
            && activation_ok
            && pool_ok
            && valid_id(&self.approver_user_id)
            && valid_id(&self.requester_user_id)
            && self.assignee_user_id.as_deref().is_none_or(valid_id)
            && valid_phase(&self.phase)
            && self.expires_at > self.suspended_at
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if self.version != SCHEMA_VERSION {
            return Err(unsupported());
        }
        let pin_ok = valid_id(self.pin.graph_id())
            && self.pin.graph_schema_version() == GRAPH_SCHEMA_VERSION;
        let pool_ok = self.approver_pool.len() <= MAX_APPROVERS
            && self.approver_pool.iter().all(|id| valid_id(id))
            && self.approver_pool.windows(2).all(|pair| pair[0] < pair[1]);
        let decider_ok = self.decided_by.as_deref().is_some_and(|id| {
            (id == self.approver_user_id || self.approver_pool.iter().any(|pool| pool == id))
                && self.assignee_user_id.as_deref() != Some(id)
                && (id != self.requester_user_id || self.phase == "completion")
        });
        let decided = match self.status {
            ApprovalStatus::Pending | ApprovalStatus::Expired => {
                self.decision.is_none()
                    && self.decided_by.is_none()
                    && self.decision_key.is_none()
                    && self.decided_at.is_none()
                    && self.note.is_none()
            }
            ApprovalStatus::Approved => {
                self.decision == Some(ApprovalDecision::Approve)
                    && decider_ok
                    && self.decided_by.as_deref().is_some_and(valid_id)
                    && self.decision_key.as_deref().is_some_and(valid_id)
                    && self
                        .decided_at
                        .is_some_and(|at| at >= self.suspended_at && at < self.expires_at)
                    && self.note.as_deref().is_none_or(valid_note)
            }
            ApprovalStatus::Rejected => {
                self.decision == Some(ApprovalDecision::Reject)
                    && decider_ok
                    && self.decided_by.as_deref().is_some_and(valid_id)
                    && self.decision_key.as_deref().is_some_and(valid_id)
                    && self
                        .decided_at
                        .is_some_and(|at| at >= self.suspended_at && at < self.expires_at)
                    && self
                        .note
                        .as_deref()
                        .is_some_and(|note| valid_note(note) && !note.trim().is_empty())
            }
        };
        let activation_ok = self.checkpoint.pin() == &self.pin
            && self.checkpoint.scope().tenant_id() == self.scope.tenant_id()
            && self.checkpoint.scope().run_id() == self.scope.run_id()
            && self.checkpoint.current_node() == Some(self.scope.node_id())
            && !self.checkpoint.is_finished()
            && !self.checkpoint.is_completed(self.scope.node_id());
        let coherent = self.scope.validate()
            && pin_ok
            && activation_ok
            && pool_ok
            && valid_id(&self.approver_user_id)
            && valid_id(&self.requester_user_id)
            && self.assignee_user_id.as_deref().is_none_or(valid_id)
            && valid_phase(&self.phase)
            && self.expires_at > self.suspended_at
            && decided;
        if !coherent {
            return Err(corrupt());
        }
        Ok(())
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn scope(&self) -> &ApprovalScope {
        &self.scope
    }

    pub fn pin(&self) -> &GraphPin {
        &self.pin
    }

    pub fn approver_user_id(&self) -> &str {
        &self.approver_user_id
    }

    pub fn approver_pool(&self) -> &[String] {
        &self.approver_pool
    }

    pub fn requester_user_id(&self) -> &str {
        &self.requester_user_id
    }

    pub fn assignee_user_id(&self) -> Option<&str> {
        self.assignee_user_id.as_deref()
    }

    pub fn phase(&self) -> &str {
        &self.phase
    }

    pub fn status(&self) -> ApprovalStatus {
        self.status
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn suspended_at(&self) -> i64 {
        self.suspended_at
    }

    pub fn expires_at(&self) -> i64 {
        self.expires_at
    }

    pub fn decision(&self) -> Option<ApprovalDecision> {
        self.decision
    }

    pub fn decided_by(&self) -> Option<&str> {
        self.decided_by.as_deref()
    }

    pub fn decision_key(&self) -> Option<&str> {
        self.decision_key.as_deref()
    }

    pub fn decided_at(&self) -> Option<i64> {
        self.decided_at
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    pub fn is_pending(&self) -> bool {
        self.status == ApprovalStatus::Pending
    }

    pub fn is_decided(&self) -> bool {
        matches!(
            self.status,
            ApprovalStatus::Approved | ApprovalStatus::Rejected
        )
    }

    pub fn verify_checkpoint(&self, checkpoint: &CheckpointState) -> Result<(), BusinessError> {
        let scope = checkpoint.scope();
        if scope.tenant_id() != self.scope.tenant_id() || scope.run_id() != self.scope.run_id() {
            return Err(scope_mismatch());
        }
        if checkpoint.is_finished()
            || checkpoint.current_node() != Some(self.scope.node_id())
            || checkpoint.pin() != &self.pin
            || !checkpoint.preserves_history_of(&self.checkpoint)
        {
            return Err(pin_mismatch());
        }
        if !same_activation_loops(checkpoint, &self.checkpoint) {
            return Err(scope_mismatch());
        }
        Ok(())
    }

    pub fn decide(&self, args: ApprovalDecideArgs<'_>) -> Result<Self, BusinessError> {
        let ApprovalDecideArgs {
            expected_revision,
            scope,
            decider_user_id,
            authority,
            action,
            note,
            key,
            now,
        } = args;
        let replay_note = if note.trim().is_empty() {
            None
        } else {
            Some(note)
        };
        let exact_replay = now >= self.suspended_at
            && self.decision_key.as_deref() == Some(key)
            && self.decided_by.as_deref() == Some(decider_user_id)
            && self.decision == Some(action)
            && self.note.as_deref() == replay_note
            && (decider_user_id == self.approver_user_id
                || self.approver_pool.iter().any(|id| id == decider_user_id));
        if exact_replay {
            if scope != &self.scope {
                return Err(scope_mismatch());
            }
            if now >= self.expires_at {
                return Err(expired());
            }
            if self.assignee_user_id.as_deref() == Some(decider_user_id)
                || (self.phase != "completion" && decider_user_id == self.requester_user_id)
            {
                return Err(self_decision());
            }
            let expected = named_authority(
                decider_user_id,
                &self.approver_user_id,
                &self.approver_pool,
                &self.requester_user_id,
                self.assignee_user_id.as_deref(),
                &self.phase,
            );
            if !expected.can_decide
                || authority.can_decide != expected.can_decide
                || authority.blocked_reason != expected.blocked_reason
            {
                return Err(not_current());
            }
        }
        let state = self.resume_at(now)?;
        if !valid_id(decider_user_id) || !valid_id(key) || !valid_note(note) {
            return Err(invalid_input());
        }
        if now < state.suspended_at {
            return Err(invalid_input());
        }
        if scope != &state.scope {
            return Err(scope_mismatch());
        }
        let effective_note = if note.trim().is_empty() {
            None
        } else {
            Some(note)
        };
        if state.decision_key.as_deref() == Some(key) {
            let replayed = state.decided_by.as_deref() == Some(decider_user_id)
                && state.decision == Some(action)
                && state.note.as_deref() == effective_note;
            return if replayed { Ok(state) } else { Err(conflict()) };
        }
        if expected_revision != state.revision {
            return Err(conflict());
        }
        match state.status {
            ApprovalStatus::Expired => return Err(expired()),
            ApprovalStatus::Approved | ApprovalStatus::Rejected => return Err(terminated()),
            ApprovalStatus::Pending => {}
        }
        if !action.approve() && effective_note.is_none() {
            return Err(reason_required());
        }
        if state.assignee_user_id.as_deref() == Some(decider_user_id) {
            return Err(self_decision());
        }
        if state.phase != "completion" && decider_user_id == state.requester_user_id {
            return Err(self_decision());
        }
        let expected = named_authority(
            decider_user_id,
            &state.approver_user_id,
            &state.approver_pool,
            &state.requester_user_id,
            state.assignee_user_id.as_deref(),
            &state.phase,
        );
        if !expected.can_decide
            || authority.can_decide != expected.can_decide
            || authority.blocked_reason != expected.blocked_reason
        {
            return Err(not_current());
        }
        let revision = state.revision.checked_add(1).ok_or_else(overflow)?;
        let mut next = state.clone();
        next.revision = revision;
        next.status = if action.approve() {
            ApprovalStatus::Approved
        } else {
            ApprovalStatus::Rejected
        };
        next.decision = Some(action);
        next.decided_by = Some(decider_user_id.to_owned());
        next.decision_key = Some(key.to_owned());
        next.decided_at = Some(now);
        next.note = effective_note.map(str::to_owned);
        Ok(next)
    }

    pub fn complete_checkpoint(
        &self,
        checkpoint: &CheckpointState,
        expected_revision: u64,
        scope: &CheckpointScope,
        lease_generation: u64,
        key: &str,
        next_node: Option<&str>,
    ) -> Result<CheckpointState, BusinessError> {
        let state = match self.resume() {
            Ok(state) => state,
            Err(error) => {
                let cp_scope = checkpoint.scope();
                if self.recorded_approval()
                    && cp_scope.tenant_id() == self.scope.tenant_id()
                    && cp_scope.run_id() == self.scope.run_id()
                    && checkpoint.pin() == &self.pin
                    && checkpoint.is_completed(self.scope.node_id())
                    && checkpoint.preserves_history_of(&self.checkpoint)
                    && same_activation_loops(checkpoint, &self.checkpoint)
                {
                    return checkpoint.complete_step(StepArgs {
                        expected_revision,
                        scope,
                        lease_generation,
                        node_id: self.scope.node_id(),
                        key,
                        output: "approved",
                        next_node,
                    });
                }
                return Err(error);
            }
        };
        let cp_scope = checkpoint.scope();
        if cp_scope.tenant_id() != state.scope.tenant_id()
            || cp_scope.run_id() != state.scope.run_id()
        {
            return Err(scope_mismatch());
        }
        if checkpoint.pin() != &state.pin {
            return Err(pin_mismatch());
        }
        if state.status != ApprovalStatus::Approved {
            return Err(not_decided());
        }
        if !checkpoint.preserves_history_of(&state.checkpoint) {
            return Err(pin_mismatch());
        }
        if !same_activation_loops(checkpoint, &state.checkpoint) {
            return Err(scope_mismatch());
        }
        if checkpoint.is_completed(state.scope.node_id()) {
            return checkpoint.complete_step(StepArgs {
                expected_revision,
                scope,
                lease_generation,
                node_id: state.scope.node_id(),
                key,
                output: "approved",
                next_node,
            });
        }
        state.verify_checkpoint(checkpoint)?;
        checkpoint.complete_step(StepArgs {
            expected_revision,
            scope,
            lease_generation,
            node_id: state.scope.node_id(),
            key,
            output: "approved",
            next_node,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::graph_document::{EdgeKind, GraphDocument, GraphEdge, GraphNode, NodeKind};
    use super::*;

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

    fn checkpoint_scope() -> CheckpointScope {
        CheckpointScope::new("tenant-1", "run-1").unwrap()
    }

    fn approval_scope() -> ApprovalScope {
        ApprovalScope::new("tenant-1", "run-1", "a", 0).unwrap()
    }

    fn pin() -> GraphPin {
        GraphPin::from_document("graph-1", 7, &document()).unwrap()
    }

    fn waiting() -> CheckpointState {
        CheckpointState::new(checkpoint_scope(), pin(), "a").unwrap()
    }

    fn running() -> CheckpointState {
        waiting().acquire_lease(0, &checkpoint_scope()).unwrap()
    }

    fn enter_with(
        approver: &str,
        pool: &[&str],
        requester: &str,
        assignee: Option<&str>,
        phase: &str,
    ) -> ApprovalState {
        ApprovalState::enter(EnterArgs {
            scope: approval_scope(),
            checkpoint: &waiting(),
            approver_user_id: approver,
            approver_pool: pool,
            requester_user_id: requester,
            assignee_user_id: assignee,
            phase,
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap()
    }

    fn suspended() -> ApprovalState {
        enter_with(
            "approver-1",
            &["pool-2", "pool-1"],
            "requester-1",
            Some("assignee-1"),
            "start",
        )
    }

    fn allow() -> TaskDecisionAuthority {
        TaskDecisionAuthority {
            can_decide: true,
            blocked_reason: None,
        }
    }

    fn deny() -> TaskDecisionAuthority {
        TaskDecisionAuthority {
            can_decide: false,
            blocked_reason: Some("blocked".into()),
        }
    }

    fn code<T>(result: Result<T, BusinessError>) -> &'static str {
        result.err().unwrap().code
    }

    #[test]
    fn enter_suspends_pending_at_revision_zero_with_checkpoint_pin() {
        let state = suspended();
        assert_eq!(state.version(), SCHEMA_VERSION);
        assert_eq!(state.scope(), &approval_scope());
        assert_eq!(state.pin().graph_id(), "graph-1");
        assert_eq!(state.pin().graph_revision(), 7);
        assert_eq!(state.pin().graph_schema_version(), GRAPH_SCHEMA_VERSION);
        assert_eq!(state.approver_user_id(), "approver-1");
        assert_eq!(state.approver_pool(), ["pool-1", "pool-2"]);
        assert_eq!(state.requester_user_id(), "requester-1");
        assert_eq!(state.assignee_user_id(), Some("assignee-1"));
        assert_eq!(state.phase(), "start");
        assert_eq!(state.status(), ApprovalStatus::Pending);
        assert_eq!(state.revision(), 0);
        assert_eq!(state.suspended_at(), 100);
        assert_eq!(state.expires_at(), 200);
        assert_eq!(state.decision(), None);
        assert_eq!(state.decided_by(), None);
        assert_eq!(state.decision_key(), None);
        assert_eq!(state.decided_at(), None);
        assert_eq!(state.note(), None);
        assert!(state.is_pending());
        assert!(!state.is_decided());
        assert!(state.verify_checkpoint(&waiting()).is_ok());
    }

    #[test]
    fn enter_rejects_checkpoint_scope_node_and_finished() {
        let foreign = CheckpointState::new(
            CheckpointScope::new("tenant-2", "run-1").unwrap(),
            pin(),
            "a",
        )
        .unwrap();
        assert_eq!(
            code(ApprovalState::enter(EnterArgs {
                scope: approval_scope(),
                checkpoint: &foreign,
                approver_user_id: "approver-1",
                approver_pool: &[],
                requester_user_id: "requester-1",
                assignee_user_id: None,
                phase: "start",
                suspended_at: 100,
                expires_at: 200
            })),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        let wrong_node = CheckpointState::new(checkpoint_scope(), pin(), "e").unwrap();
        assert_eq!(
            code(ApprovalState::enter(EnterArgs {
                scope: approval_scope(),
                checkpoint: &wrong_node,
                approver_user_id: "approver-1",
                approver_pool: &[],
                requester_user_id: "requester-1",
                assignee_user_id: None,
                phase: "start",
                suspended_at: 100,
                expires_at: 200
            })),
            "GRAPH_APPROVAL_PIN_MISMATCH"
        );
        let finished = running()
            .finish(1, &checkpoint_scope(), 1, "fin-key")
            .unwrap();
        assert_eq!(
            code(ApprovalState::enter(EnterArgs {
                scope: approval_scope(),
                checkpoint: &finished,
                approver_user_id: "approver-1",
                approver_pool: &[],
                requester_user_id: "requester-1",
                assignee_user_id: None,
                phase: "start",
                suspended_at: 100,
                expires_at: 200
            })),
            "GRAPH_APPROVAL_PIN_MISMATCH"
        );
    }

    #[test]
    fn enter_rejects_bad_window_phase_pool_and_ids() {
        let checkpoint = waiting();
        assert_eq!(
            code(ApprovalState::enter(EnterArgs {
                scope: approval_scope(),
                checkpoint: &checkpoint,
                approver_user_id: "approver-1",
                approver_pool: &[],
                requester_user_id: "requester-1",
                assignee_user_id: None,
                phase: "start",
                suspended_at: 200,
                expires_at: 200
            })),
            "GRAPH_APPROVAL_INPUT_INVALID"
        );
        assert_eq!(
            code(ApprovalState::enter(EnterArgs {
                scope: approval_scope(),
                checkpoint: &checkpoint,
                approver_user_id: "approver-1",
                approver_pool: &[],
                requester_user_id: "requester-1",
                assignee_user_id: None,
                phase: "start",
                suspended_at: 300,
                expires_at: 200
            })),
            "GRAPH_APPROVAL_INPUT_INVALID"
        );
        assert_eq!(
            code(ApprovalState::enter(EnterArgs {
                scope: approval_scope(),
                checkpoint: &checkpoint,
                approver_user_id: "approver-1",
                approver_pool: &[],
                requester_user_id: "requester-1",
                assignee_user_id: None,
                phase: "middle",
                suspended_at: 100,
                expires_at: 200
            })),
            "GRAPH_APPROVAL_INPUT_INVALID"
        );
        assert_eq!(
            code(ApprovalState::enter(EnterArgs {
                scope: approval_scope(),
                checkpoint: &checkpoint,
                approver_user_id: "approver-1",
                approver_pool: &["pool-1", "pool-1"],
                requester_user_id: "requester-1",
                assignee_user_id: None,
                phase: "start",
                suspended_at: 100,
                expires_at: 200
            })),
            "GRAPH_APPROVAL_INPUT_INVALID"
        );
        assert_eq!(
            code(ApprovalState::enter(EnterArgs {
                scope: approval_scope(),
                checkpoint: &checkpoint,
                approver_user_id: "has space",
                approver_pool: &[],
                requester_user_id: "requester-1",
                assignee_user_id: None,
                phase: "start",
                suspended_at: 100,
                expires_at: 200
            })),
            "GRAPH_APPROVAL_INPUT_INVALID"
        );
        let many: Vec<String> = (0..MAX_APPROVERS + 1)
            .map(|index| format!("p{index}"))
            .collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(
            code(ApprovalState::enter(EnterArgs {
                scope: approval_scope(),
                checkpoint: &checkpoint,
                approver_user_id: "approver-1",
                approver_pool: &refs,
                requester_user_id: "requester-1",
                assignee_user_id: None,
                phase: "start",
                suspended_at: 100,
                expires_at: 200
            })),
            "GRAPH_APPROVAL_INPUT_INVALID"
        );
    }

    #[test]
    fn approve_decides_and_records_evidence() {
        let state = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        assert_eq!(state.status(), ApprovalStatus::Approved);
        assert_eq!(state.revision(), 1);
        assert_eq!(state.decision(), Some(ApprovalDecision::Approve));
        assert_eq!(state.decided_by(), Some("approver-1"));
        assert_eq!(state.decision_key(), Some("k1"));
        assert_eq!(state.decided_at(), Some(150));
        assert_eq!(state.note(), None);
        assert!(state.is_decided());
        assert!(!state.is_pending());
    }

    #[test]
    fn pool_member_can_reject_with_reason() {
        let state = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "pool-2",
                authority: &allow(),
                action: ApprovalDecision::Reject,
                note: "needs fixes",
                key: "k1",
                now: 150,
            })
            .unwrap();
        assert_eq!(state.status(), ApprovalStatus::Rejected);
        assert_eq!(state.revision(), 1);
        assert_eq!(state.decision(), Some(ApprovalDecision::Reject));
        assert_eq!(state.decided_by(), Some("pool-2"));
        assert_eq!(state.note(), Some("needs fixes"));
    }

    #[test]
    fn reject_requires_reason() {
        for note in ["", "   "] {
            assert_eq!(
                code(suspended().decide(ApprovalDecideArgs {
                    expected_revision: 0,
                    scope: &approval_scope(),
                    decider_user_id: "approver-1",
                    authority: &allow(),
                    action: ApprovalDecision::Reject,
                    note,
                    key: "k1",
                    now: 150
                })),
                "REASON_REQUIRED",
                "{note:?}"
            );
        }
    }

    #[test]
    fn decide_rejects_wrong_scope_and_stale_revision() {
        let foreign = ApprovalScope::new("tenant-1", "run-1", "a", 1).unwrap();
        assert_eq!(
            code(suspended().decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &foreign,
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        assert_eq!(
            code(suspended().decide(ApprovalDecideArgs {
                expected_revision: 9,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_REVISION_CONFLICT"
        );
    }

    #[test]
    fn decide_requires_current_authority() {
        let denied = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &deny(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap_err();
        assert_eq!(denied.code, "GRAPH_APPROVAL_NOT_CURRENT_APPROVER");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        assert_eq!(
            code(suspended().decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "stranger",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
    }

    #[test]
    fn decide_blocks_self_decision() {
        let assignee_state = enter_with(
            "assignee-1",
            &[],
            "requester-1",
            Some("assignee-1"),
            "start",
        );
        let blocked = assignee_state
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "assignee-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap_err();
        assert_eq!(blocked.code, "GRAPH_APPROVAL_SELF_DECISION");
        assert_eq!(blocked.kind, FailureKind::Forbidden);
        let requester_start = enter_with("requester-1", &[], "requester-1", None, "start");
        assert_eq!(
            code(requester_start.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "requester-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_SELF_DECISION"
        );
        assert_eq!(
            code(assignee_state.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "assignee-1",
                authority: &deny(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_SELF_DECISION"
        );
        assert_eq!(
            code(requester_start.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "requester-1",
                authority: &deny(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_SELF_DECISION"
        );
        let requester_completion =
            enter_with("requester-1", &[], "requester-1", None, "completion");
        let completion_approved = requester_completion
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "requester-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        assert_eq!(completion_approved.status(), ApprovalStatus::Approved);
        assert_eq!(completion_approved.decided_by(), Some("requester-1"));
        assert_eq!(
            code(requester_completion.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "requester-1",
                authority: &deny(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let requester_pool_completion = enter_with(
            "approver-1",
            &["requester-1"],
            "requester-1",
            None,
            "completion",
        );
        let pool_completion_rejected = requester_pool_completion
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "requester-1",
                authority: &allow(),
                action: ApprovalDecision::Reject,
                note: "cancel completion",
                key: "k1",
                now: 150,
            })
            .unwrap();
        assert_eq!(pool_completion_rejected.status(), ApprovalStatus::Rejected);
        assert_eq!(pool_completion_rejected.decided_by(), Some("requester-1"));
        let assignee_pool_completion = enter_with(
            "approver-1",
            &["assignee-1"],
            "requester-1",
            Some("assignee-1"),
            "completion",
        );
        assert_eq!(
            code(assignee_pool_completion.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "assignee-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_SELF_DECISION"
        );
        let assignee_named_completion = enter_with(
            "assignee-1",
            &[],
            "requester-1",
            Some("assignee-1"),
            "completion",
        );
        assert_eq!(
            code(assignee_named_completion.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "assignee-1",
                authority: &allow(),
                action: ApprovalDecision::Reject,
                note: "self",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_SELF_DECISION"
        );
    }

    #[test]
    fn named_authority_blocks_assignee_always_and_requester_outside_completion() {
        let pool = vec!["pool-1".to_string()];
        assert!(
            !named_authority(
                "stranger",
                "approver-1",
                &pool,
                "requester-1",
                None,
                "start"
            )
            .can_decide
        );
        assert!(
            named_authority(
                "approver-1",
                "approver-1",
                &pool,
                "requester-1",
                None,
                "start"
            )
            .can_decide
        );
        assert!(
            named_authority("pool-1", "approver-1", &pool, "requester-1", None, "start").can_decide
        );
        let assignee = named_authority(
            "assignee-1",
            "assignee-1",
            &pool,
            "requester-1",
            Some("assignee-1"),
            "start",
        );
        assert!(!assignee.can_decide);
        assert_eq!(
            assignee.blocked_reason.as_deref(),
            Some("This approval would be a self-approval.")
        );
        assert!(
            !named_authority(
                "requester-1",
                "requester-1",
                &pool,
                "requester-1",
                None,
                "start"
            )
            .can_decide
        );
        let requester_completion = named_authority(
            "requester-1",
            "requester-1",
            &pool,
            "requester-1",
            None,
            "completion",
        );
        assert!(requester_completion.can_decide);
        assert_eq!(requester_completion.blocked_reason, None);
        let pool_with_both = vec!["assignee-1".to_string(), "requester-1".to_string()];
        for phase in ["start", "completion"] {
            assert_eq!(
                named_authority(
                    "requester-1",
                    "approver-1",
                    &pool_with_both,
                    "requester-1",
                    Some("assignee-1"),
                    phase,
                )
                .can_decide,
                phase == "completion",
                "{phase}"
            );
            assert!(
                !named_authority(
                    "assignee-1",
                    "approver-1",
                    &pool_with_both,
                    "requester-1",
                    Some("assignee-1"),
                    phase,
                )
                .can_decide,
                "{phase}"
            );
        }
    }

    #[test]
    fn decide_rejects_forged_authority_that_disagrees_with_stored_scope() {
        let forged_allow = TaskDecisionAuthority {
            can_decide: true,
            blocked_reason: Some("forged".into()),
        };
        assert_eq!(
            code(suspended().decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &forged_allow,
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let allow_for_other = named_authority(
            "approver-1",
            "approver-1",
            &[],
            "requester-1",
            None,
            "start",
        );
        assert!(allow_for_other.can_decide);
        assert_eq!(
            code(suspended().decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "stranger",
                authority: &allow_for_other,
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let deny_for_other =
            named_authority("stranger", "approver-1", &[], "requester-1", None, "start");
        assert!(!deny_for_other.can_decide);
        assert_eq!(
            code(suspended().decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "pool-1",
                authority: &deny_for_other,
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let deny_without_reason = TaskDecisionAuthority {
            can_decide: false,
            blocked_reason: None,
        };
        assert_eq!(
            code(suspended().decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &deny_without_reason,
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        let completion = enter_with(
            "approver-1",
            &["requester-1"],
            "requester-1",
            None,
            "completion",
        );
        assert_eq!(
            code(completion.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "requester-1",
                authority: &deny(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
    }

    #[test]
    fn expiry_boundary_closes_the_window() {
        assert!(
            suspended()
                .decide(ApprovalDecideArgs {
                    expected_revision: 0,
                    scope: &approval_scope(),
                    decider_user_id: "approver-1",
                    authority: &allow(),
                    action: ApprovalDecision::Approve,
                    note: "",
                    key: "k1",
                    now: 199
                })
                .is_ok()
        );
        for now in [200, 201] {
            assert_eq!(
                code(suspended().decide(ApprovalDecideArgs {
                    expected_revision: 0,
                    scope: &approval_scope(),
                    decider_user_id: "approver-1",
                    authority: &allow(),
                    action: ApprovalDecision::Approve,
                    note: "",
                    key: "k1",
                    now
                })),
                "GRAPH_APPROVAL_EXPIRED",
                "{now}"
            );
        }
        let expired = suspended().resume_at(200).unwrap();
        assert_eq!(expired.status(), ApprovalStatus::Expired);
        assert_eq!(expired.revision(), 0);
        assert_eq!(
            code(expired.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_EXPIRED"
        );
        assert_eq!(
            suspended().resume_at(199).unwrap().status(),
            ApprovalStatus::Pending
        );
        let approved = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        assert_eq!(
            approved.resume_at(9_999).unwrap().status(),
            ApprovalStatus::Approved
        );
    }

    #[test]
    fn replay_same_decision_is_idempotent() {
        let applied = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let replayed = applied
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        assert_eq!(replayed, applied);
        assert_eq!(
            code(applied.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &deny(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(
            code(applied.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 9_999
            })),
            "GRAPH_APPROVAL_EXPIRED"
        );
    }

    #[test]
    fn delegated_replay_rechecks_authority_expiry_and_self() {
        let applied = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "pool-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        assert_eq!(
            applied
                .decide(ApprovalDecideArgs {
                    expected_revision: 1,
                    scope: &approval_scope(),
                    decider_user_id: "pool-1",
                    authority: &allow(),
                    action: ApprovalDecision::Approve,
                    note: "",
                    key: "k1",
                    now: 150
                })
                .unwrap(),
            applied
        );
        let denied = applied
            .decide(ApprovalDecideArgs {
                expected_revision: 1,
                scope: &approval_scope(),
                decider_user_id: "pool-1",
                authority: &deny(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap_err();
        assert_eq!(denied.code, "GRAPH_APPROVAL_NOT_CURRENT_APPROVER");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        for now in [200, 9_999] {
            assert_eq!(
                code(applied.decide(ApprovalDecideArgs {
                    expected_revision: 1,
                    scope: &approval_scope(),
                    decider_user_id: "pool-1",
                    authority: &allow(),
                    action: ApprovalDecision::Approve,
                    note: "",
                    key: "k1",
                    now
                })),
                "GRAPH_APPROVAL_EXPIRED",
                "{now}"
            );
        }
        let mut requester_pool =
            enter_with("approver-1", &["requester-1"], "requester-1", None, "start");
        requester_pool.status = ApprovalStatus::Approved;
        requester_pool.decision = Some(ApprovalDecision::Approve);
        requester_pool.decided_by = Some("requester-1".into());
        requester_pool.decision_key = Some("k1".into());
        requester_pool.decided_at = Some(150);
        requester_pool.revision = 1;
        assert_eq!(
            code(requester_pool.decide(ApprovalDecideArgs {
                expected_revision: 1,
                scope: &approval_scope(),
                decider_user_id: "requester-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_SELF_DECISION"
        );
        let mut assignee_pool = enter_with(
            "approver-1",
            &["assignee-1"],
            "requester-1",
            Some("assignee-1"),
            "start",
        );
        assignee_pool.status = ApprovalStatus::Approved;
        assignee_pool.decision = Some(ApprovalDecision::Approve);
        assignee_pool.decided_by = Some("assignee-1".into());
        assignee_pool.decision_key = Some("k1".into());
        assignee_pool.decided_at = Some(150);
        assignee_pool.revision = 1;
        assert_eq!(
            code(assignee_pool.decide(ApprovalDecideArgs {
                expected_revision: 1,
                scope: &approval_scope(),
                decider_user_id: "assignee-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_SELF_DECISION"
        );
    }

    #[test]
    fn delegated_replay_rejects_wrong_scope_before_other_denials() {
        let applied = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "pool-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let foreign = ApprovalScope::new("tenant-1", "run-1", "a", 1).unwrap();
        assert_eq!(
            code(applied.decide(ApprovalDecideArgs {
                expected_revision: 1,
                scope: &foreign,
                decider_user_id: "pool-1",
                authority: &deny(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 9_999
            })),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        assert_eq!(
            code(applied.decide(ApprovalDecideArgs {
                expected_revision: 1,
                scope: &foreign,
                decider_user_id: "pool-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn older_token_cannot_decide_reassigned_attempt() {
        let applied = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        assert_eq!(applied.decided_by(), Some("approver-1"));
        assert_eq!(applied.decision_key(), Some("k1"));
        let reassigned_assignee =
            enter_with("approver-2", &[], "requester-1", Some("approver-1"), "start");
        assert_eq!(
            code(reassigned_assignee.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_SELF_DECISION"
        );
        assert_eq!(reassigned_assignee.status(), ApprovalStatus::Pending);
        assert_eq!(reassigned_assignee.revision(), 0);
        let reassigned_requester = enter_with("approver-2", &[], "approver-1", None, "start");
        assert_eq!(
            code(reassigned_requester.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_SELF_DECISION"
        );
        assert_eq!(reassigned_requester.status(), ApprovalStatus::Pending);
        let reassigned_approver = enter_with(
            "approver-2",
            &["pool-9"],
            "requester-1",
            Some("assignee-1"),
            "start",
        );
        assert_eq!(
            code(reassigned_approver.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_NOT_CURRENT_APPROVER"
        );
        assert_eq!(reassigned_approver.status(), ApprovalStatus::Pending);
        assert_eq!(reassigned_approver.decision_key(), None);
        let decided = reassigned_approver
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-2",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k2",
                now: 150,
            })
            .unwrap();
        assert_eq!(decided.status(), ApprovalStatus::Approved);
        assert_eq!(decided.decided_by(), Some("approver-2"));
        assert_eq!(decided.decision_key(), Some("k2"));
    }

    #[test]
    fn replay_after_decider_reassignment_is_rejected() {
        let applied = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let mut reassigned = applied.clone();
        reassigned.approver_user_id = "approver-2".into();
        assert_eq!(
            code(reassigned.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
        let mut reassigned_assignee = applied.clone();
        reassigned_assignee.assignee_user_id = Some("approver-1".into());
        assert_eq!(
            code(reassigned_assignee.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_SELF_DECISION"
        );
    }

    #[test]
    fn replay_key_with_other_decision_conflicts() {
        let applied = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        assert_eq!(
            code(applied.decide(ApprovalDecideArgs {
                expected_revision: 1,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Reject,
                note: "changed",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.decide(ApprovalDecideArgs {
                expected_revision: 1,
                scope: &approval_scope(),
                decider_user_id: "pool-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.decide(ApprovalDecideArgs {
                expected_revision: 1,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "late note",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_REVISION_CONFLICT"
        );
    }

    #[test]
    fn new_key_after_decision_is_terminated() {
        let applied = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        assert_eq!(
            code(applied.decide(ApprovalDecideArgs {
                expected_revision: 1,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k2",
                now: 150
            })),
            "GRAPH_APPROVAL_TERMINATED"
        );
        let rejected = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Reject,
                note: "no",
                key: "k1",
                now: 150,
            })
            .unwrap();
        assert_eq!(
            code(rejected.decide(ApprovalDecideArgs {
                expected_revision: 1,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k2",
                now: 150
            })),
            "GRAPH_APPROVAL_TERMINATED"
        );
    }

    #[test]
    fn decide_rejects_input_before_suspension_and_bad_fields() {
        assert_eq!(
            code(suspended().decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 99
            })),
            "GRAPH_APPROVAL_INPUT_INVALID"
        );
        let long_note = "é".repeat(MAX_REASON + 1);
        assert_eq!(
            code(suspended().decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: &long_note,
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_INPUT_INVALID"
        );
        assert_eq!(
            code(suspended().decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "has space",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_INPUT_INVALID"
        );
        assert_eq!(
            code(suspended().decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "",
                now: 150
            })),
            "GRAPH_APPROVAL_INPUT_INVALID"
        );
    }

    #[test]
    fn revision_overflow_is_rejected_without_wrapping() {
        let mut forged = suspended();
        forged.revision = u64::MAX;
        assert_eq!(
            code(forged.decide(ApprovalDecideArgs {
                expected_revision: u64::MAX,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_APPROVAL_OVERFLOW"
        );
    }

    #[test]
    fn round_trip_preserves_state_and_rejects_corrupt_shapes() {
        let pending = suspended();
        let encoded = pending.encode().unwrap();
        assert!(encoded.starts_with("{\"version\":2,\"scope\":{"));
        assert_eq!(ApprovalState::parse(&encoded).unwrap(), pending);
        let approved = pending
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        assert_eq!(
            ApprovalState::parse(&approved.encode().unwrap()).unwrap(),
            approved
        );
        let extra = encoded.replacen('{', "{\"extra\":true,", 1);
        assert_eq!(
            code(ApprovalState::parse(&extra)),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
        let stale = encoded.replace("\"version\":2", "\"version\":3");
        assert_eq!(
            code(ApprovalState::parse(&stale)),
            "GRAPH_VERSION_UNSUPPORTED"
        );
        let mut incoherent = suspended();
        incoherent.status = ApprovalStatus::Approved;
        assert_eq!(code(incoherent.encode()), "GRAPH_APPROVAL_STATE_INVALID");
        let mut pending_with_decider = suspended();
        pending_with_decider.decided_by = Some("approver-1".into());
        assert_eq!(
            code(pending_with_decider.resume()),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
        let mut rejected_without_note = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Reject,
                note: "no",
                key: "k1",
                now: 150,
            })
            .unwrap();
        rejected_without_note.note = None;
        assert_eq!(
            code(rejected_without_note.encode()),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
        let mut forged_self = approved.clone();
        forged_self.decided_by = Some("assignee-1".into());
        assert_eq!(code(forged_self.encode()), "GRAPH_APPROVAL_STATE_INVALID");
        let mut forged_stranger = approved.clone();
        forged_stranger.decided_by = Some("stranger-1".into());
        assert_eq!(
            code(forged_stranger.encode()),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
        let mut forged_requester = approved.clone();
        forged_requester.decided_by = Some("requester-1".into());
        assert_eq!(
            code(forged_requester.encode()),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
    }

    #[test]
    fn unsupported_version_is_rejected_on_decide() {
        let mut stale = suspended();
        stale.version = SCHEMA_VERSION + 1;
        assert_eq!(
            code(stale.decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150
            })),
            "GRAPH_VERSION_UNSUPPORTED"
        );
    }

    #[test]
    fn checkpoint_resume_requires_approval_and_completes_step() {
        let checkpoint = running();
        let pending = ApprovalState::enter(EnterArgs {
            scope: approval_scope(),
            checkpoint: &checkpoint,
            approver_user_id: "approver-1",
            approver_pool: &["pool-1"],
            requester_user_id: "requester-1",
            assignee_user_id: Some("assignee-1"),
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        assert_eq!(
            code(pending.complete_checkpoint(
                &checkpoint,
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_NOT_DECIDED"
        );
        let approved = pending
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let resumed = approved
            .complete_checkpoint(&checkpoint, 1, &checkpoint_scope(), 1, "step-k", Some("e"))
            .unwrap();
        assert_eq!(resumed.revision(), 2);
        assert_eq!(resumed.current_node(), Some("e"));
        assert_eq!(resumed.step_output("a"), Some("approved"));
        assert!(resumed.is_completed("a"));
        let replayed = approved
            .complete_checkpoint(&resumed, 1, &checkpoint_scope(), 1, "step-k", Some("e"))
            .unwrap();
        assert_eq!(replayed, resumed);
    }

    #[test]
    fn checkpoint_resume_rejects_rejected_and_foreign_pin() {
        let checkpoint = running();
        let pending = ApprovalState::enter(EnterArgs {
            scope: approval_scope(),
            checkpoint: &checkpoint,
            approver_user_id: "approver-1",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: None,
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        let rejected = pending
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Reject,
                note: "no",
                key: "k1",
                now: 150,
            })
            .unwrap();
        assert_eq!(
            code(rejected.complete_checkpoint(
                &checkpoint,
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_NOT_DECIDED"
        );
        let approved = pending
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let other_pin = GraphPin::from_document("graph-1", 8, &document()).unwrap();
        let foreign = CheckpointState::new(checkpoint_scope(), other_pin, "a").unwrap();
        assert_eq!(
            code(
                approved
                    .verify_checkpoint(&foreign)
                    .map(|()| approved.clone())
            ),
            "GRAPH_APPROVAL_PIN_MISMATCH"
        );
        assert_eq!(
            code(approved.complete_checkpoint(
                &foreign,
                0,
                &checkpoint_scope(),
                0,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_PIN_MISMATCH"
        );
    }

    #[test]
    fn checkpoint_resume_replay_retained_after_release_waiting_transition() {
        let approved = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let resumed = approved
            .complete_checkpoint(&running(), 1, &checkpoint_scope(), 1, "step-k", Some("e"))
            .unwrap();
        let released = resumed.release_lease(2, &checkpoint_scope(), 1).unwrap();
        assert_eq!(released.status(), CheckpointStatus::Waiting);
        assert_eq!(released.revision(), 3);
        assert_eq!(released.lease_generation(), 1);
        assert_eq!(
            approved
                .complete_checkpoint(&released, 1, &checkpoint_scope(), 1, "step-k", Some("e"))
                .unwrap(),
            released
        );
    }

    #[test]
    fn checkpoint_resume_denies_stale_release_and_retains_after_reacquire() {
        let approved = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let released = running().release_lease(1, &checkpoint_scope(), 1).unwrap();
        assert_eq!(released.status(), CheckpointStatus::Waiting);
        assert_eq!(released.revision(), 2);
        assert_eq!(released.lease_generation(), 1);
        assert_eq!(
            code(approved.complete_checkpoint(
                &released,
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
        assert_eq!(
            code(approved.complete_checkpoint(
                &released,
                2,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_CHECKPOINT_NOT_RUNNING"
        );
        let reacquired = released.acquire_lease(2, &checkpoint_scope()).unwrap();
        let resumed = approved
            .complete_checkpoint(&reacquired, 3, &checkpoint_scope(), 2, "step-k", Some("e"))
            .unwrap();
        assert_eq!(resumed.revision(), 4);
        assert_eq!(resumed.current_node(), Some("e"));
        assert_eq!(resumed.step_output("a"), Some("approved"));
    }

    #[test]
    fn checkpoint_resume_replay_denied_after_migration_changes_pin() {
        let approved = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let migrated_pin = GraphPin::from_document("graph-1", 8, &document()).unwrap();
        let migrated = CheckpointState::new(checkpoint_scope(), migrated_pin, "a")
            .unwrap()
            .acquire_lease(0, &checkpoint_scope())
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &checkpoint_scope(),
                lease_generation: 1,
                node_id: "a",
                key: "step-k",
                output: "approved",
                next_node: Some("e"),
            })
            .unwrap();
        assert!(migrated.is_completed("a"));
        assert_eq!(
            code(approved.complete_checkpoint(
                &migrated,
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_PIN_MISMATCH"
        );
    }

    #[test]
    fn resolved_approval_rejects_checkpoint_at_replaced_pending_node() {
        let approved = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let replaced = CheckpointState::new(checkpoint_scope(), pin(), "e")
            .unwrap()
            .acquire_lease(0, &checkpoint_scope())
            .unwrap();
        assert_eq!(
            code(approved.complete_checkpoint(
                &replaced,
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_PIN_MISMATCH"
        );
        assert_eq!(replaced.current_node(), Some("e"));
        assert_eq!(replaced.revision(), 1);
        assert!(!replaced.is_completed("a"));
        assert!(!replaced.is_completed("e"));
    }

    #[test]
    fn rehydrate_rejects_forged_completion_decider_from_pool() {
        let completion = enter_with(
            "approver-1",
            &["assignee-1", "requester-1"],
            "requester-1",
            Some("assignee-1"),
            "completion",
        );
        let approved = completion
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let encoded = approved.encode().unwrap();
        assert_eq!(ApprovalState::parse(&encoded).unwrap(), approved);
        {
            let forged = "assignee-1";
            let tampered = encoded.replace(
                "\"decidedBy\":\"approver-1\"",
                &format!("\"decidedBy\":\"{forged}\""),
            );
            assert_ne!(tampered, encoded, "{forged}");
            assert_eq!(
                code(ApprovalState::parse(&tampered)),
                "GRAPH_APPROVAL_STATE_INVALID",
                "{forged}"
            );
            let mut mutated = approved.clone();
            mutated.decided_by = Some(forged.into());
            assert_eq!(
                code(mutated.resume()),
                "GRAPH_APPROVAL_STATE_INVALID",
                "{forged}"
            );
            assert_eq!(
                code(mutated.encode()),
                "GRAPH_APPROVAL_STATE_INVALID",
                "{forged}"
            );
        }
        let requester_tampered = encoded.replace(
            "\"decidedBy\":\"approver-1\"",
            "\"decidedBy\":\"requester-1\"",
        );
        assert_ne!(requester_tampered, encoded);
        assert!(ApprovalState::parse(&requester_tampered).is_ok());
    }

    #[test]
    fn completion_requester_approval_resumes_checkpoint() {
        let checkpoint = running();
        let pending = ApprovalState::enter(EnterArgs {
            scope: approval_scope(),
            checkpoint: &checkpoint,
            approver_user_id: "requester-1",
            approver_pool: &["pool-1"],
            requester_user_id: "requester-1",
            assignee_user_id: None,
            phase: "completion",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        let approved = pending
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "requester-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let resumed = approved
            .complete_checkpoint(&checkpoint, 1, &checkpoint_scope(), 1, "step-k", Some("e"))
            .unwrap();
        assert!(resumed.is_completed("a"));
        assert_eq!(resumed.current_node(), Some("e"));
        let mut forged = approved;
        forged.decided_by = Some("stranger-1".into());
        assert_eq!(
            code(forged.complete_checkpoint(
                &checkpoint,
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
    }

    #[test]
    fn earlier_activation_approval_rejects_restarted_rewound_and_migrated_checkpoint() {
        let entered = CheckpointState::new(checkpoint_scope(), pin(), "s")
            .unwrap()
            .acquire_lease(0, &checkpoint_scope())
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &checkpoint_scope(),
                lease_generation: 1,
                node_id: "s",
                key: "s-k",
                output: "started",
                next_node: Some("a"),
            })
            .unwrap();
        let pending = ApprovalState::enter(EnterArgs {
            scope: approval_scope(),
            checkpoint: &entered,
            approver_user_id: "approver-1",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: None,
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        let approved = pending
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let resumed = approved
            .complete_checkpoint(&entered, 2, &checkpoint_scope(), 1, "step-k", Some("e"))
            .unwrap();
        assert_eq!(resumed.revision(), 3);
        assert!(resumed.is_completed("a"));
        let restarted = CheckpointState::new(checkpoint_scope(), pin(), "a")
            .unwrap()
            .acquire_lease(0, &checkpoint_scope())
            .unwrap();
        assert_eq!(
            code(approved.verify_checkpoint(&restarted)),
            "GRAPH_APPROVAL_PIN_MISMATCH"
        );
        assert_eq!(
            code(approved.complete_checkpoint(
                &restarted,
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_PIN_MISMATCH"
        );
        let rewound = CheckpointState::new(checkpoint_scope(), pin(), "s")
            .unwrap()
            .acquire_lease(0, &checkpoint_scope())
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &checkpoint_scope(),
                lease_generation: 1,
                node_id: "s",
                key: "other-k",
                output: "rewound",
                next_node: Some("a"),
            })
            .unwrap();
        assert_eq!(
            code(approved.verify_checkpoint(&rewound)),
            "GRAPH_APPROVAL_PIN_MISMATCH"
        );
        assert_eq!(
            code(approved.complete_checkpoint(
                &rewound,
                2,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_PIN_MISMATCH"
        );
        let migrated_pin = GraphPin::from_document("graph-1", 8, &document()).unwrap();
        let migrated = CheckpointState::new(checkpoint_scope(), migrated_pin, "a")
            .unwrap()
            .acquire_lease(0, &checkpoint_scope())
            .unwrap();
        assert_eq!(
            code(approved.complete_checkpoint(
                &migrated,
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_PIN_MISMATCH"
        );
    }

    #[test]
    fn revoked_assignment_blocks_fresh_completion_but_preserves_recorded_replay() {
        let pooled = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "pool-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let resumed = pooled
            .complete_checkpoint(&running(), 1, &checkpoint_scope(), 1, "step-k", Some("e"))
            .unwrap();
        assert!(resumed.is_completed("a"));
        let mut pooled_revoked = pooled.clone();
        pooled_revoked.approver_pool.clear();
        assert_eq!(
            code(pooled_revoked.complete_checkpoint(
                &running(),
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
        assert_eq!(
            pooled_revoked
                .complete_checkpoint(&resumed, 1, &checkpoint_scope(), 1, "step-k", Some("e"))
                .unwrap(),
            resumed
        );
        let named = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let named_resumed = named
            .complete_checkpoint(&running(), 1, &checkpoint_scope(), 1, "step-k", Some("e"))
            .unwrap();
        let mut named_revoked = named;
        named_revoked.approver_user_id = "approver-2".into();
        assert_eq!(
            code(named_revoked.complete_checkpoint(
                &running(),
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
        assert_eq!(
            named_revoked
                .complete_checkpoint(
                    &named_resumed,
                    1,
                    &checkpoint_scope(),
                    1,
                    "step-k",
                    Some("e"),
                )
                .unwrap(),
            named_resumed
        );
        let mut stale_pending = suspended();
        stale_pending.approver_pool.clear();
        stale_pending.approver_user_id = "approver-2".into();
        assert_eq!(
            code(stale_pending.complete_checkpoint(
                &running(),
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_NOT_DECIDED"
        );
        assert_eq!(
            code(stale_pending.complete_checkpoint(
                &resumed,
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_NOT_DECIDED"
        );
    }

    #[test]
    fn recorded_replay_rejects_self_decided_approvals() {
        let pooled = suspended()
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "pool-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let resumed = pooled
            .complete_checkpoint(&running(), 1, &checkpoint_scope(), 1, "step-k", Some("e"))
            .unwrap();
        let mut assignee = pooled.clone();
        assignee.decided_by = Some("assignee-1".into());
        assert_eq!(
            code(assignee.complete_checkpoint(
                &resumed,
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
        let mut requester = pooled;
        requester.decided_by = Some("requester-1".into());
        assert_eq!(
            code(requester.complete_checkpoint(
                &resumed,
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
        let completion = enter_with(
            "approver-1",
            &["pool-1"],
            "requester-1",
            Some("assignee-1"),
            "completion",
        )
        .decide(ApprovalDecideArgs {
            expected_revision: 0,
            scope: &approval_scope(),
            decider_user_id: "pool-1",
            authority: &allow(),
            action: ApprovalDecision::Approve,
            note: "",
            key: "k1",
            now: 150,
        })
        .unwrap();
        let completion_resumed = completion
            .complete_checkpoint(&running(), 1, &checkpoint_scope(), 1, "step-k", Some("e"))
            .unwrap();
        let mut completion_assignee = completion.clone();
        completion_assignee.decided_by = Some("assignee-1".into());
        assert_eq!(
            code(completion_assignee.complete_checkpoint(
                &completion_resumed,
                1,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
        let mut completion_requester = completion;
        completion_requester.decided_by = Some("requester-1".into());
        completion_requester.approver_pool.clear();
        assert_eq!(
            completion_requester
                .complete_checkpoint(
                    &completion_resumed,
                    1,
                    &checkpoint_scope(),
                    1,
                    "step-k",
                    Some("e"),
                )
                .unwrap(),
            completion_resumed
        );
    }

    #[test]
    fn legacy_v1_without_checkpoint_needs_supplied_snapshot() {
        let pending = suspended();
        let encoded = pending.encode().unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        value["version"] = serde_json::Value::from(1);
        value.as_object_mut().unwrap().remove("checkpoint");
        let legacy = value.to_string();
        assert_eq!(
            code(ApprovalState::parse(&legacy)),
            "GRAPH_VERSION_UNSUPPORTED"
        );
        assert_eq!(
            ApprovalState::parse_with_checkpoint(&legacy, &waiting()).unwrap(),
            pending
        );
        let wrong_node = CheckpointState::new(checkpoint_scope(), pin(), "e").unwrap();
        assert_eq!(
            code(ApprovalState::parse_with_checkpoint(&legacy, &wrong_node)),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
        let mut stamped: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        stamped["version"] = serde_json::Value::from(1);
        let stamped = stamped.to_string();
        assert_eq!(
            code(ApprovalState::parse(&stamped)),
            "GRAPH_VERSION_UNSUPPORTED"
        );
        assert_eq!(
            ApprovalState::parse_with_checkpoint(&stamped, &waiting()).unwrap(),
            pending
        );
        assert_eq!(
            code(ApprovalState::parse_with_checkpoint(&stamped, &wrong_node)),
            "GRAPH_APPROVAL_STATE_INVALID"
        );
    }

    #[test]
    fn loop_advanced_activation_rejects_stale_approval() {
        let entered = waiting()
            .acquire_lease(0, &checkpoint_scope())
            .unwrap()
            .add_loop(1, &checkpoint_scope(), 1, "loop-1", 3)
            .unwrap();
        let pending = ApprovalState::enter(EnterArgs {
            scope: approval_scope(),
            checkpoint: &entered,
            approver_user_id: "approver-1",
            approver_pool: &[],
            requester_user_id: "requester-1",
            assignee_user_id: None,
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        let approved = pending
            .decide(ApprovalDecideArgs {
                expected_revision: 0,
                scope: &approval_scope(),
                decider_user_id: "approver-1",
                authority: &allow(),
                action: ApprovalDecision::Approve,
                note: "",
                key: "k1",
                now: 150,
            })
            .unwrap();
        let advanced = entered
            .advance_loop(2, &checkpoint_scope(), 1, "loop-1", "lk1")
            .unwrap();
        assert_eq!(advanced.loop_state("loop-1").unwrap().iteration(), 1);
        assert_eq!(
            code(approved.verify_checkpoint(&advanced)),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        assert_eq!(
            code(approved.complete_checkpoint(
                &advanced,
                3,
                &checkpoint_scope(),
                1,
                "step-k",
                Some("e"),
            )),
            "GRAPH_APPROVAL_SCOPE_MISMATCH"
        );
        let extended = entered
            .add_loop(2, &checkpoint_scope(), 1, "loop-2", 3)
            .unwrap();
        let resumed = approved
            .complete_checkpoint(&extended, 3, &checkpoint_scope(), 1, "step-k", Some("e"))
            .unwrap();
        assert!(resumed.is_completed("a"));
        assert_eq!(resumed.loop_state("loop-1").unwrap().iteration(), 0);
    }

    #[test]
    fn large_checkpoint_round_trips_within_raised_cap() {
        let mut checkpoint = running();
        let mut revision = 1;
        for index in 0..512 {
            let node = format!("n{index:03}-{}", "n".repeat(120));
            let key = format!("k{index:03}-{}", "k".repeat(120));
            checkpoint = checkpoint
                .complete_step(StepArgs {
                    expected_revision: revision,
                    scope: &checkpoint_scope(),
                    lease_generation: 1,
                    node_id: &node,
                    key: &key,
                    output: &"x".repeat(480),
                    next_node: Some("a"),
                })
                .unwrap();
            revision += 1;
        }
        let pool: Vec<String> = (0..64)
            .map(|index| format!("p{index:02}-{}", "p".repeat(120)))
            .collect();
        let pool_refs: Vec<&str> = pool.iter().map(String::as_str).collect();
        let state = ApprovalState::enter(EnterArgs {
            scope: approval_scope(),
            checkpoint: &checkpoint,
            approver_user_id: "approver-1",
            approver_pool: &pool_refs,
            requester_user_id: "requester-1",
            assignee_user_id: None,
            phase: "start",
            suspended_at: 100,
            expires_at: 200,
        })
        .unwrap();
        let encoded = state.encode().unwrap();
        assert!(encoded.len() > 380_000);
        assert!(encoded.len() > checkpoint.encode().unwrap().len());
        assert!(MAX_BYTES > CHECKPOINT_MAX_BYTES);
        assert_eq!(ApprovalState::parse(&encoded).unwrap(), state);
    }
}
