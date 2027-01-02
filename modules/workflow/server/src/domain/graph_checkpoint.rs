use super::graph_document::{
    GraphDocument, NodeKind, SCHEMA_VERSION as GRAPH_SCHEMA_VERSION, SubflowPin,
};
use super::graph_loop::{LoopOperation, LoopState, LoopStatus};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_BYTES: usize = 512 * 1024;
pub const MAX_ID_CHARS: usize = 128;
pub const MAX_STEPS: usize = 512;
pub const MAX_LOOPS: usize = 64;
pub const MAX_OUTPUT_CHARS: usize = 16 * 1024;
pub const MAX_STORED_OUTPUT_BYTES: usize = 256 * 1024;

fn invalid_input() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_CHECKPOINT_INPUT_INVALID",
        "Provide a valid tenant, run, graph, node, lease, and step key.",
    )
}

fn output_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_CHECKPOINT_OUTPUT_INVALID",
        "Provide step output within the stored output limit.",
    )
}

fn limit_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_CHECKPOINT_LIMIT_INVALID",
        "Provide a checkpoint within the step and loop limits.",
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
        "GRAPH_CHECKPOINT_REVISION_CONFLICT",
        "Reload the checkpoint and retry the transition.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_CHECKPOINT_SCOPE_MISMATCH",
        "Provide a transition for this tenant and run.",
    )
}

fn pin_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_CHECKPOINT_PIN_MISMATCH",
        "Provide the graph document revision pinned by this checkpoint.",
    )
}

fn lease_fenced() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_CHECKPOINT_LEASE_FENCED",
        "Reload the checkpoint and acquire the current lease.",
    )
}

fn lease_held() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_CHECKPOINT_LEASE_HELD",
        "The checkpoint is already leased; reload and retry.",
    )
}

fn not_running() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_CHECKPOINT_NOT_RUNNING",
        "Acquire the checkpoint lease before running a step.",
    )
}

fn reconciliation_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_CHECKPOINT_RECONCILIATION_REQUIRED",
        "Reconcile the in-flight step outcome before resuming this checkpoint.",
    )
}

fn loop_unknown() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_CHECKPOINT_LOOP_UNKNOWN",
        "Provide a loop registered on this checkpoint.",
    )
}

fn terminated() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_CHECKPOINT_TERMINATED",
        "The checkpoint has already finished.",
    )
}

fn overflow() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_CHECKPOINT_OVERFLOW",
        "The checkpoint revision cannot advance further.",
    )
}

fn corrupt() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_CHECKPOINT_STATE_INVALID",
        "Provide a valid persisted checkpoint state.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn valid_output(value: &str) -> bool {
    value.chars().count() <= MAX_OUTPUT_CHARS && !value.contains('\0')
}

fn loop_preserves(prior: &LoopState, next: &LoopState) -> bool {
    if next.limit() != prior.limit() {
        return false;
    }
    if prior.status() != LoopStatus::Active {
        return prior == next;
    }
    if next.iteration() < prior.iteration() || next.revision() < prior.revision() {
        return false;
    }
    let d_iter = u64::from(next.iteration() - prior.iteration());
    let d_rev = next.revision() - prior.revision();
    if d_iter > d_rev {
        return false;
    }
    match next.status() {
        LoopStatus::Active => {
            if d_rev == 0 {
                prior == next
            } else {
                d_iter == d_rev
                    && next.last_operation() == Some(LoopOperation::Advance)
                    && (d_iter != 1 || next.last_key() != prior.last_key())
            }
        }
        LoopStatus::Exhausted => {
            if next.iteration() != next.limit() {
                return false;
            }
            if d_rev == 0 {
                next.last_key() == prior.last_key()
                    && next.last_operation() == prior.last_operation()
            } else {
                d_iter == d_rev
                    && next.last_operation() == Some(LoopOperation::Advance)
                    && (d_iter != 1 || next.last_key() != prior.last_key())
            }
        }
        LoopStatus::Completed => {
            next.iteration() < next.limit()
                && next.last_operation() == Some(LoopOperation::Complete)
                && d_rev == d_iter + 1
                && (d_iter != 0 || next.last_key() != prior.last_key())
        }
    }
}

fn loop_new_coherent(entry: &LoopState) -> bool {
    let iteration = u64::from(entry.iteration());
    match entry.status() {
        LoopStatus::Active => {
            entry.revision() == iteration
                && match entry.last_operation() {
                    None => iteration == 0 && entry.last_key().is_none(),
                    Some(LoopOperation::Advance) => iteration > 0 && entry.last_key().is_some(),
                    Some(LoopOperation::Complete) => false,
                }
        }
        LoopStatus::Exhausted => {
            entry.iteration() == entry.limit()
                && entry.revision() == iteration
                && entry.last_operation() == Some(LoopOperation::Advance)
                && entry.last_key().is_some()
        }
        LoopStatus::Completed => {
            entry.iteration() < entry.limit()
                && entry.revision() == iteration + 1
                && entry.last_operation() == Some(LoopOperation::Complete)
                && entry.last_key().is_some()
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CheckpointScope {
    tenant_id: String,
    run_id: String,
}

impl CheckpointScope {
    pub fn new(tenant_id: &str, run_id: &str) -> Result<Self, BusinessError> {
        if !valid_id(tenant_id) || !valid_id(run_id) {
            return Err(invalid_input());
        }
        Ok(Self {
            tenant_id: tenant_id.to_owned(),
            run_id: run_id.to_owned(),
        })
    }

    pub fn tenant_id(&self) -> &str {
        &self.tenant_id
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    fn validate(&self) -> bool {
        valid_id(&self.tenant_id) && valid_id(&self.run_id)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GraphPin {
    graph_id: String,
    graph_revision: u64,
    graph_schema_version: u32,
}

impl GraphPin {
    pub fn from_document(
        graph_id: &str,
        graph_revision: u64,
        document: &GraphDocument,
    ) -> Result<Self, BusinessError> {
        if !valid_id(graph_id) || graph_revision == 0 {
            return Err(invalid_input());
        }
        Ok(Self {
            graph_id: graph_id.to_owned(),
            graph_revision,
            graph_schema_version: document.schema_version,
        })
    }

    pub fn graph_id(&self) -> &str {
        &self.graph_id
    }

    pub fn graph_revision(&self) -> u64 {
        self.graph_revision
    }

    pub fn graph_schema_version(&self) -> u32 {
        self.graph_schema_version
    }

    pub fn verify_document(&self, document: &GraphDocument) -> Result<(), BusinessError> {
        if document.schema_version != self.graph_schema_version {
            return Err(pin_mismatch());
        }
        Ok(())
    }

    fn validate(&self) -> bool {
        valid_id(&self.graph_id)
            && self.graph_revision >= 1
            && self.graph_schema_version == GRAPH_SCHEMA_VERSION
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubflowProof {
    pin: SubflowPin,
    output: String,
}

impl SubflowProof {
    pub fn new(pin: SubflowPin, output: &str) -> Result<Self, BusinessError> {
        if !valid_id(&pin.workflow_id)
            || pin.version == 0
            || pin.digest.len() != 64
            || !pin
                .digest
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
            || !valid_output(output)
        {
            return Err(invalid_input());
        }
        Ok(Self {
            pin,
            output: output.to_owned(),
        })
    }

    pub fn pin(&self) -> &SubflowPin {
        &self.pin
    }

    pub fn output(&self) -> &str {
        &self.output
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CheckpointStatus {
    Waiting,
    Running,
    Finished,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct StepReceipt {
    node_id: String,
    key: String,
    output: String,
}

impl StepReceipt {
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn output(&self) -> &str {
        &self.output
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawCheckpointState")]
pub struct CheckpointState {
    version: u32,
    scope: CheckpointScope,
    pin: GraphPin,
    status: CheckpointStatus,
    revision: u64,
    lease_generation: u64,
    current_node: Option<String>,
    steps: Vec<StepReceipt>,
    loops: Vec<LoopState>,
    finish_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawCheckpointState {
    version: u32,
    scope: CheckpointScope,
    pin: GraphPin,
    status: CheckpointStatus,
    revision: u64,
    lease_generation: u64,
    current_node: Option<String>,
    steps: Vec<StepReceipt>,
    loops: Vec<LoopState>,
    finish_key: Option<String>,
}

impl TryFrom<RawCheckpointState> for CheckpointState {
    type Error = BusinessError;

    fn try_from(raw: RawCheckpointState) -> Result<Self, BusinessError> {
        let mut steps = raw.steps;
        steps.sort_by(|left, right| left.node_id.cmp(&right.node_id));
        let mut loops = raw.loops;
        loops.sort_by(|left, right| left.loop_id().cmp(right.loop_id()));
        let state = Self {
            version: raw.version,
            scope: raw.scope,
            pin: raw.pin,
            status: raw.status,
            revision: raw.revision,
            lease_generation: raw.lease_generation,
            current_node: raw.current_node,
            steps,
            loops,
            finish_key: raw.finish_key,
        };
        state.validate()?;
        Ok(state)
    }
}

pub struct StepArgs<'a> {
    pub expected_revision: u64,
    pub scope: &'a CheckpointScope,
    pub lease_generation: u64,
    pub node_id: &'a str,
    pub key: &'a str,
    pub output: &'a str,
    pub next_node: Option<&'a str>,
}

pub struct SubflowStepArgs<'a> {
    pub expected_revision: u64,
    pub scope: &'a CheckpointScope,
    pub lease_generation: u64,
    pub node_id: &'a str,
    pub key: &'a str,
    pub proof: &'a SubflowProof,
    pub next_node: Option<&'a str>,
}

impl CheckpointState {
    pub fn new(
        scope: CheckpointScope,
        pin: GraphPin,
        start_node: &str,
    ) -> Result<Self, BusinessError> {
        if !scope.validate() || !pin.validate() || !valid_id(start_node) {
            return Err(invalid_input());
        }
        Ok(Self {
            version: SCHEMA_VERSION,
            scope,
            pin,
            status: CheckpointStatus::Waiting,
            revision: 0,
            lease_generation: 0,
            current_node: Some(start_node.to_owned()),
            steps: Vec::new(),
            loops: Vec::new(),
            finish_key: None,
        })
    }

    pub fn for_document(
        scope: CheckpointScope,
        graph_id: &str,
        graph_revision: u64,
        document: &GraphDocument,
        start_node: &str,
    ) -> Result<Self, BusinessError> {
        document.validate()?;
        if document.node(start_node).is_none() {
            return Err(invalid_input());
        }
        let pin = GraphPin::from_document(graph_id, graph_revision, document)?;
        Self::new(scope, pin, start_node)
    }

    pub fn parse(json: &str) -> Result<Self, BusinessError> {
        if json.len() > MAX_BYTES {
            return Err(corrupt());
        }
        let raw: RawCheckpointState = serde_json::from_str(json).map_err(|_| corrupt())?;
        Self::try_from(raw)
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
        if self.status == CheckpointStatus::Finished {
            return Err(terminated());
        }
        if self.status == CheckpointStatus::Running && self.current_node.is_some() {
            return Err(reconciliation_required());
        }
        let mut next = self.clone();
        if next.status == CheckpointStatus::Running {
            next.status = CheckpointStatus::Waiting;
        }
        Ok(next)
    }

    pub fn resume_for(&self, document: &GraphDocument) -> Result<Self, BusinessError> {
        let state = self.resume()?;
        state.verify_document(document)?;
        Ok(state)
    }

    pub fn verify_document(&self, document: &GraphDocument) -> Result<(), BusinessError> {
        self.pin.verify_document(document)
    }

    fn checked(&self) -> Result<Self, BusinessError> {
        self.validate()?;
        Ok(self.clone())
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if self.version != SCHEMA_VERSION {
            return Err(unsupported());
        }
        let coherent = match self.status {
            CheckpointStatus::Waiting => self.finish_key.is_none(),
            CheckpointStatus::Running => self.finish_key.is_none() && self.lease_generation >= 1,
            CheckpointStatus::Finished => {
                self.lease_generation >= 1 && self.finish_key.as_deref().is_some_and(valid_id)
            }
        };
        let pending_ok = self.status == CheckpointStatus::Finished
            || self.current_node.is_some()
            || !self.steps.is_empty();
        let steps_ok = self.steps.len() <= MAX_STEPS
            && self.steps.iter().all(|step| {
                valid_id(&step.node_id) && valid_id(&step.key) && valid_output(&step.output)
            })
            && self
                .steps
                .windows(2)
                .all(|pair| pair[0].node_id < pair[1].node_id);
        let keys_unique = {
            let mut keys: Vec<&str> = self.steps.iter().map(|step| step.key.as_str()).collect();
            keys.sort_unstable();
            keys.windows(2).all(|pair| pair[0] != pair[1])
        };
        let stored = self
            .steps
            .iter()
            .map(|step| step.output.len())
            .sum::<usize>();
        let loops_ok = self.loops.len() <= MAX_LOOPS
            && self
                .loops
                .windows(2)
                .all(|pair| pair[0].loop_id() < pair[1].loop_id());
        let current_ok = self.current_node.as_deref().is_none_or(valid_id)
            && self
                .steps
                .iter()
                .all(|step| self.current_node.as_deref() != Some(step.node_id.as_str()));
        let mut progress = match u64::try_from(self.steps.len()) {
            Ok(value) => value,
            Err(_) => return Err(corrupt()),
        };
        for entry in &self.loops {
            match progress.checked_add(entry.revision()) {
                Some(value) => progress = value,
                None => return Err(corrupt()),
            }
        }
        let revision_ok = self.revision >= progress;
        if !coherent
            || !pending_ok
            || !self.scope.validate()
            || !self.pin.validate()
            || !steps_ok
            || !keys_unique
            || stored > MAX_STORED_OUTPUT_BYTES
            || !loops_ok
            || !current_ok
            || !revision_ok
        {
            return Err(corrupt());
        }
        Ok(())
    }

    fn total_output_bytes(&self) -> usize {
        self.steps.iter().map(|step| step.output.len()).sum()
    }

    fn guard_scope(&self, scope: &CheckpointScope) -> Result<(), BusinessError> {
        if scope != &self.scope {
            return Err(scope_mismatch());
        }
        Ok(())
    }

    fn guard_lease(&self, lease_generation: u64) -> Result<(), BusinessError> {
        if lease_generation != self.lease_generation {
            return Err(lease_fenced());
        }
        Ok(())
    }

    fn guard_revision(&self, expected_revision: u64) -> Result<(), BusinessError> {
        if expected_revision != self.revision {
            return Err(conflict());
        }
        Ok(())
    }

    fn guard_running(&self) -> Result<(), BusinessError> {
        match self.status {
            CheckpointStatus::Running => Ok(()),
            CheckpointStatus::Waiting => Err(not_running()),
            CheckpointStatus::Finished => Err(terminated()),
        }
    }

    fn next_revision(state: &Self) -> Result<u64, BusinessError> {
        state.revision.checked_add(1).ok_or_else(overflow)
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn scope(&self) -> &CheckpointScope {
        &self.scope
    }

    pub fn pin(&self) -> &GraphPin {
        &self.pin
    }

    pub fn status(&self) -> CheckpointStatus {
        self.status
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn lease_generation(&self) -> u64 {
        self.lease_generation
    }

    pub fn current_node(&self) -> Option<&str> {
        self.current_node.as_deref()
    }

    pub fn steps(&self) -> &[StepReceipt] {
        &self.steps
    }

    pub fn loops(&self) -> &[LoopState] {
        &self.loops
    }

    pub fn finish_key(&self) -> Option<&str> {
        self.finish_key.as_deref()
    }

    pub fn is_finished(&self) -> bool {
        self.status == CheckpointStatus::Finished
    }

    pub fn is_completed(&self, node_id: &str) -> bool {
        self.steps.iter().any(|step| step.node_id == node_id)
    }

    pub fn step_output(&self, node_id: &str) -> Option<&str> {
        self.steps
            .iter()
            .find(|step| step.node_id == node_id)
            .map(|step| step.output.as_str())
    }

    pub fn loop_state(&self, loop_id: &str) -> Option<&LoopState> {
        self.loops.iter().find(|entry| entry.loop_id() == loop_id)
    }

    pub(crate) fn preserves_history_of(&self, prior: &Self) -> bool {
        if self.validate().is_err() || prior.validate().is_err() {
            return false;
        }
        if prior.status == CheckpointStatus::Finished {
            return self == prior;
        }
        if self.scope != prior.scope || self.pin.graph_id != prior.pin.graph_id {
            return false;
        }
        if self.revision < prior.revision || self.lease_generation < prior.lease_generation {
            return false;
        }
        if prior.status == CheckpointStatus::Waiting
            && matches!(
                self.status,
                CheckpointStatus::Running | CheckpointStatus::Finished
            )
            && self.lease_generation <= prior.lease_generation
        {
            return false;
        }
        if !prior.steps.iter().all(|step| self.steps.contains(step)) {
            return false;
        }
        let delta = self.revision - prior.revision;
        if delta == 0 {
            if self.pin != prior.pin
                || self.steps != prior.steps
                || self.current_node != prior.current_node
                || self.finish_key != prior.finish_key
                || self.lease_generation != prior.lease_generation
            {
                return false;
            }
            let status_ok = self.status == prior.status
                || (prior.status == CheckpointStatus::Running
                    && self.status == CheckpointStatus::Waiting
                    && prior.current_node.is_none());
            if !status_ok {
                return false;
            }
        }
        if !prior.loops.iter().all(|entry| {
            self.loops
                .iter()
                .find(|next| next.loop_id() == entry.loop_id())
                .is_some_and(|next| loop_preserves(entry, next))
        }) {
            return false;
        }
        let cost =
            u64::try_from(self.steps.len().saturating_sub(prior.steps.len())).unwrap_or(u64::MAX);
        let Some(mut cost) = cost.checked_add(self.lease_generation - prior.lease_generation)
        else {
            return false;
        };
        let pin_changed = self.pin != prior.pin;
        let loops_changed = self.loops.len() != prior.loops.len()
            || prior.loops.iter().any(|entry| {
                self.loops
                    .iter()
                    .find(|next| next.loop_id() == entry.loop_id())
                    .is_some_and(|next| next != entry)
            });
        if prior.status == CheckpointStatus::Waiting
            && self.lease_generation == prior.lease_generation
            && (self.steps.len() != prior.steps.len() || loops_changed)
        {
            return false;
        }
        if pin_changed
            && prior.status == CheckpointStatus::Running
            && self.status != CheckpointStatus::Waiting
            && self.lease_generation == prior.lease_generation
        {
            return false;
        }
        if pin_changed {
            let Some(value) = cost.checked_add(1) else {
                return false;
            };
            cost = value;
        }
        if self.status == CheckpointStatus::Finished && self.current_node.is_some() {
            return false;
        }
        if self.status != CheckpointStatus::Finished
            && self.steps.len() == prior.steps.len()
            && self.current_node != prior.current_node
        {
            return false;
        }
        if self.status != CheckpointStatus::Finished
            && let Some(pending) = prior.current_node.as_deref()
            && self.current_node.as_deref() != Some(pending)
            && !self.steps.iter().any(|step| step.node_id == pending)
        {
            return false;
        }
        let entering_finished =
            prior.status != CheckpointStatus::Finished && self.status == CheckpointStatus::Finished;
        if entering_finished {
            let Some(value) = cost.checked_add(1) else {
                return false;
            };
            cost = value;
        }
        for entry in &prior.loops {
            let next = self
                .loops
                .iter()
                .find(|candidate| candidate.loop_id() == entry.loop_id())
                .unwrap();
            let Some(value) = cost.checked_add(next.revision() - entry.revision()) else {
                return false;
            };
            cost = value;
        }
        for entry in &self.loops {
            if prior
                .loops
                .iter()
                .any(|existing| existing.loop_id() == entry.loop_id())
            {
                continue;
            }
            if !loop_new_coherent(entry) {
                return false;
            }
            let spent = entry
                .revision()
                .max(u64::from(entry.iteration()))
                .checked_add(1);
            let Some(spent) = spent else {
                return false;
            };
            let Some(value) = cost.checked_add(spent) else {
                return false;
            };
            cost = value;
        }
        cost <= delta
    }

    pub fn acquire_lease(
        &self,
        expected_revision: u64,
        scope: &CheckpointScope,
    ) -> Result<Self, BusinessError> {
        let state = self.checked()?;
        state.guard_scope(scope)?;
        state.guard_revision(expected_revision)?;
        match state.status {
            CheckpointStatus::Finished => return Err(terminated()),
            CheckpointStatus::Running => return Err(lease_held()),
            CheckpointStatus::Waiting => {}
        }
        let revision = Self::next_revision(&state)?;
        let generation = state.lease_generation.checked_add(1).ok_or_else(overflow)?;
        let mut next = state.clone();
        next.revision = revision;
        next.lease_generation = generation;
        next.status = CheckpointStatus::Running;
        Ok(next)
    }

    pub fn release_lease(
        &self,
        expected_revision: u64,
        scope: &CheckpointScope,
        lease_generation: u64,
    ) -> Result<Self, BusinessError> {
        let state = self.checked()?;
        state.guard_scope(scope)?;
        if state.status == CheckpointStatus::Waiting
            && lease_generation == state.lease_generation
        {
            return Ok(state);
        }
        state.guard_lease(lease_generation)?;
        state.guard_revision(expected_revision)?;
        state.guard_running()?;
        let revision = Self::next_revision(&state)?;
        let mut next = state.clone();
        next.revision = revision;
        next.status = CheckpointStatus::Waiting;
        Ok(next)
    }

    pub fn complete_step(&self, args: StepArgs<'_>) -> Result<Self, BusinessError> {
        let StepArgs {
            expected_revision,
            scope,
            lease_generation,
            node_id,
            key,
            output,
            next_node,
        } = args;
        let state = self.checked()?;
        if !valid_id(node_id) || !valid_id(key) {
            return Err(invalid_input());
        }
        if next_node.is_some_and(|node| !valid_id(node)) {
            return Err(invalid_input());
        }
        if !valid_output(output) {
            return Err(output_invalid());
        }
        state.guard_scope(scope)?;
        state.guard_lease(lease_generation)?;
        if let Some(existing) = state.steps.iter().find(|step| step.node_id == node_id) {
            return if existing.key == key && existing.output == output {
                Ok(state)
            } else {
                Err(conflict())
            };
        }
        if state.steps.iter().any(|step| step.key == key) {
            return Err(conflict());
        }
        state.guard_revision(expected_revision)?;
        state.guard_running()?;
        if next_node.is_some_and(|node| state.is_completed(node)) {
            return Err(invalid_input());
        }
        if state.steps.len() >= MAX_STEPS {
            return Err(limit_invalid());
        }
        if state.total_output_bytes() + output.len() > MAX_STORED_OUTPUT_BYTES {
            return Err(output_invalid());
        }
        let revision = Self::next_revision(&state)?;
        let mut next = state.clone();
        next.steps.push(StepReceipt {
            node_id: node_id.to_owned(),
            key: key.to_owned(),
            output: output.to_owned(),
        });
        next.steps
            .sort_by(|left, right| left.node_id.cmp(&right.node_id));
        next.revision = revision;
        next.current_node = next_node.map(str::to_owned);
        Ok(next)
    }

    pub fn complete_step_for(
        &self,
        document: &GraphDocument,
        args: StepArgs<'_>,
    ) -> Result<Self, BusinessError> {
        let StepArgs {
            expected_revision,
            scope,
            lease_generation,
            node_id,
            key,
            output,
            next_node,
        } = args;
        self.verify_document(document)?;
        if !valid_id(key) {
            return Err(invalid_input());
        }
        let node = document.node(node_id).ok_or_else(invalid_input)?;
        if node.kind == NodeKind::Subflow {
            return Err(invalid_input());
        }
        if let Some(next) = next_node
            && document.node(next).is_none()
        {
            return Err(invalid_input());
        }
        match self.steps.iter().find(|step| step.node_id == node_id) {
            Some(receipt) => {
                if receipt.key() != key {
                    return Err(conflict());
                }
            }
            None => {
                if self.current_node() != Some(node_id) {
                    return Err(invalid_input());
                }
            }
        }
        self.complete_step(StepArgs {
            expected_revision,
            scope,
            lease_generation,
            node_id,
            key,
            output,
            next_node,
        })
    }

    pub fn complete_subflow_step(
        &self,
        document: &GraphDocument,
        args: SubflowStepArgs<'_>,
    ) -> Result<Self, BusinessError> {
        let SubflowStepArgs {
            expected_revision,
            scope,
            lease_generation,
            node_id,
            key,
            proof,
            next_node,
        } = args;
        self.verify_document(document)?;
        if !valid_id(key) {
            return Err(invalid_input());
        }
        if document.node(node_id).map(|node| node.kind) != Some(NodeKind::Subflow) {
            return Err(invalid_input());
        }
        let expected = document.subflow_pin(node_id).ok_or_else(pin_mismatch)?;
        if proof.pin() != &expected {
            return Err(pin_mismatch());
        }
        if let Some(next) = next_node
            && document.node(next).is_none()
        {
            return Err(invalid_input());
        }
        let stored = format!("subflow:{}:{}", proof.pin().digest, key);
        match self.steps.iter().find(|step| step.node_id == node_id) {
            Some(receipt) => {
                if receipt.key() != key {
                    return Err(conflict());
                }
            }
            None => {
                if self.current_node() != Some(node_id) {
                    return Err(invalid_input());
                }
            }
        }
        self.complete_step(StepArgs {
            expected_revision,
            scope,
            lease_generation,
            node_id,
            key,
            output: &stored,
            next_node,
        })
    }

    pub fn finish(
        &self,
        expected_revision: u64,
        scope: &CheckpointScope,
        lease_generation: u64,
        key: &str,
    ) -> Result<Self, BusinessError> {
        let state = self.checked()?;
        if !valid_id(key) {
            return Err(invalid_input());
        }
        state.guard_scope(scope)?;
        state.guard_lease(lease_generation)?;
        if state.status == CheckpointStatus::Finished && state.finish_key.as_deref() == Some(key) {
            return Ok(state);
        }
        state.guard_revision(expected_revision)?;
        state.guard_running()?;
        let revision = Self::next_revision(&state)?;
        let mut next = state.clone();
        next.revision = revision;
        next.status = CheckpointStatus::Finished;
        next.current_node = None;
        next.finish_key = Some(key.to_owned());
        Ok(next)
    }

    pub fn finish_for(
        &self,
        document: &GraphDocument,
        expected_revision: u64,
        scope: &CheckpointScope,
        lease_generation: u64,
        key: &str,
    ) -> Result<Self, BusinessError> {
        self.verify_document(document)?;
        if let Some(current) = self.current_node() {
            let node = document.node(current).ok_or_else(invalid_input)?;
            if node.kind != NodeKind::End {
                return Err(invalid_input());
            }
        }
        self.finish(expected_revision, scope, lease_generation, key)
    }

    pub fn add_loop(
        &self,
        expected_revision: u64,
        scope: &CheckpointScope,
        lease_generation: u64,
        loop_id: &str,
        limit: u32,
    ) -> Result<Self, BusinessError> {
        let state = self.checked()?;
        if !valid_id(loop_id) {
            return Err(invalid_input());
        }
        state.guard_scope(scope)?;
        state.guard_lease(lease_generation)?;
        state.guard_revision(expected_revision)?;
        state.guard_running()?;
        if state.loop_state(loop_id).is_some() {
            return Err(conflict());
        }
        if state.loops.len() >= MAX_LOOPS {
            return Err(limit_invalid());
        }
        let entry = LoopState::new(loop_id, limit)?;
        let revision = Self::next_revision(&state)?;
        let mut next = state.clone();
        next.loops.push(entry);
        next.loops
            .sort_by(|left, right| left.loop_id().cmp(right.loop_id()));
        next.revision = revision;
        Ok(next)
    }

    pub fn advance_loop(
        &self,
        expected_revision: u64,
        scope: &CheckpointScope,
        lease_generation: u64,
        loop_id: &str,
        key: &str,
    ) -> Result<Self, BusinessError> {
        let state = self.checked()?;
        if !valid_id(loop_id) || !valid_id(key) {
            return Err(invalid_input());
        }
        state.guard_scope(scope)?;
        state.guard_lease(lease_generation)?;
        let entry = state.loop_state(loop_id).ok_or_else(loop_unknown)?;
        if entry.last_key() == Some(key) && entry.last_operation() == Some(LoopOperation::Advance) {
            return Ok(state);
        }
        state.guard_revision(expected_revision)?;
        state.guard_running()?;
        let updated = entry.advance(entry.revision(), key)?;
        let revision = Self::next_revision(&state)?;
        let mut next = state.clone();
        if let Some(slot) = next
            .loops
            .iter_mut()
            .find(|candidate| candidate.loop_id() == loop_id)
        {
            *slot = updated;
        }
        next.revision = revision;
        Ok(next)
    }

    pub fn complete_loop(
        &self,
        expected_revision: u64,
        scope: &CheckpointScope,
        lease_generation: u64,
        loop_id: &str,
        key: &str,
    ) -> Result<Self, BusinessError> {
        let state = self.checked()?;
        if !valid_id(loop_id) || !valid_id(key) {
            return Err(invalid_input());
        }
        state.guard_scope(scope)?;
        state.guard_lease(lease_generation)?;
        let entry = state.loop_state(loop_id).ok_or_else(loop_unknown)?;
        if entry.last_key() == Some(key) && entry.last_operation() == Some(LoopOperation::Complete)
        {
            return Ok(state);
        }
        state.guard_revision(expected_revision)?;
        state.guard_running()?;
        let updated = entry.complete(entry.revision(), key)?;
        let revision = Self::next_revision(&state)?;
        let mut next = state.clone();
        if let Some(slot) = next
            .loops
            .iter_mut()
            .find(|candidate| candidate.loop_id() == loop_id)
        {
            *slot = updated;
        }
        next.revision = revision;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::super::graph_document::{EdgeKind, GraphEdge, GraphNode, NodeKind};
    use super::super::graph_loop::LoopStatus;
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
                    id: "t".into(),
                    kind: NodeKind::Task,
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
                    to: "t".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
                GraphEdge {
                    id: "e2".into(),
                    from: "t".into(),
                    to: "e".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
            ],
        )
        .unwrap()
    }

    fn scope() -> CheckpointScope {
        CheckpointScope::new("tenant-1", "run-1").unwrap()
    }

    fn foreign_scope() -> CheckpointScope {
        CheckpointScope::new("tenant-2", "run-1").unwrap()
    }

    fn pin() -> GraphPin {
        GraphPin::from_document("graph-1", 7, &document()).unwrap()
    }

    fn waiting() -> CheckpointState {
        CheckpointState::new(scope(), pin(), "t").unwrap()
    }

    fn running() -> CheckpointState {
        waiting().acquire_lease(0, &scope()).unwrap()
    }

    fn receipt(node_id: &str, key: &str, output: &str) -> StepReceipt {
        StepReceipt {
            node_id: node_id.to_owned(),
            key: key.to_owned(),
            output: output.to_owned(),
        }
    }

    fn code<T>(result: Result<T, BusinessError>) -> &'static str {
        result.err().unwrap().code
    }

    #[test]
    fn new_starts_waiting_at_revision_zero_with_pin() {
        let state = waiting();
        assert_eq!(state.version(), SCHEMA_VERSION);
        assert_eq!(state.scope(), &scope());
        assert_eq!(state.pin().graph_id(), "graph-1");
        assert_eq!(state.pin().graph_revision(), 7);
        assert_eq!(state.pin().graph_schema_version(), GRAPH_SCHEMA_VERSION);
        assert_eq!(state.status(), CheckpointStatus::Waiting);
        assert_eq!(state.revision(), 0);
        assert_eq!(state.lease_generation(), 0);
        assert_eq!(state.current_node(), Some("t"));
        assert!(state.steps().is_empty());
        assert!(state.loops().is_empty());
        assert_eq!(state.finish_key(), None);
        assert!(!state.is_finished());
    }

    #[test]
    fn new_rejects_invalid_scope_pin_and_start() {
        assert_eq!(
            code(CheckpointState::new(
                CheckpointScope {
                    tenant_id: "has space".to_owned(),
                    run_id: "run-1".to_owned(),
                },
                pin(),
                "t"
            )),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        assert_eq!(
            code(CheckpointState::new(
                scope(),
                GraphPin {
                    graph_id: "graph-1".to_owned(),
                    graph_revision: 7,
                    graph_schema_version: 99,
                },
                "t"
            )),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        assert_eq!(
            code(CheckpointState::new(scope(), pin(), "has space")),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        assert_eq!(
            code(CheckpointScope::new("has space", "run-1")),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        assert_eq!(
            code(CheckpointScope::new("tenant-1", "")),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
    }

    #[test]
    fn for_document_pins_revision_and_requires_known_start() {
        let state = CheckpointState::for_document(scope(), "graph-1", 7, &document(), "t").unwrap();
        assert_eq!(state.pin().graph_revision(), 7);
        assert_eq!(state.current_node(), Some("t"));
        assert_eq!(
            code(CheckpointState::for_document(
                scope(),
                "graph-1",
                7,
                &document(),
                "ghost"
            )),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        assert_eq!(
            code(CheckpointState::for_document(
                scope(),
                "has space",
                7,
                &document(),
                "t"
            )),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        assert_eq!(
            code(GraphPin::from_document("has space", 7, &document())),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
    }

    #[test]
    fn acquire_moves_to_running_and_bumps_generation() {
        let state = running();
        assert_eq!(state.status(), CheckpointStatus::Running);
        assert_eq!(state.revision(), 1);
        assert_eq!(state.lease_generation(), 1);
        assert_eq!(state.current_node(), Some("t"));
    }

    #[test]
    fn acquire_rejects_wrong_scope_and_stale_revision() {
        assert_eq!(
            code(waiting().acquire_lease(0, &foreign_scope())),
            "GRAPH_CHECKPOINT_SCOPE_MISMATCH"
        );
        assert_eq!(
            code(waiting().acquire_lease(9, &scope())),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
    }

    #[test]
    fn acquire_while_running_is_held() {
        assert_eq!(
            code(running().acquire_lease(1, &scope())),
            "GRAPH_CHECKPOINT_LEASE_HELD"
        );
    }

    #[test]
    fn complete_step_records_output_and_advances_current() {
        let state = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("u"),
            })
            .unwrap();
        assert_eq!(state.status(), CheckpointStatus::Running);
        assert_eq!(state.revision(), 2);
        assert_eq!(state.lease_generation(), 1);
        assert_eq!(state.current_node(), Some("u"));
        assert_eq!(state.steps().len(), 1);
        assert_eq!(state.steps()[0].node_id(), "t");
        assert_eq!(state.steps()[0].key(), "k1");
        assert_eq!(state.steps()[0].output(), "done");
        assert!(state.is_completed("t"));
        assert!(!state.is_completed("u"));
        assert_eq!(state.step_output("t"), Some("done"));
        assert_eq!(state.step_output("u"), None);
    }

    #[test]
    fn complete_step_replay_same_key_and_output_is_idempotent() {
        let applied = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("u"),
            })
            .unwrap();
        let replayed = applied
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("u"),
            })
            .unwrap();
        assert_eq!(replayed, applied);
        assert_eq!(replayed.revision(), 2);
        assert_eq!(replayed.steps().len(), 1);
    }

    #[test]
    fn complete_step_same_node_other_key_or_output_conflicts() {
        let applied = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("u"),
            })
            .unwrap();
        assert_eq!(
            code(applied.complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k2",
                output: "done",
                next_node: Some("u")
            })),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "other",
                next_node: Some("u")
            })),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope(),
                lease_generation: 1,
                node_id: "u",
                key: "k1",
                output: "done",
                next_node: None
            })),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
    }

    #[test]
    fn complete_step_requires_running_current_lease_and_revision() {
        assert_eq!(
            code(waiting().complete_step(StepArgs {
                expected_revision: 0,
                scope: &scope(),
                lease_generation: 0,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: None
            })),
            "GRAPH_CHECKPOINT_NOT_RUNNING"
        );
        assert_eq!(
            code(running().complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 9,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: None
            })),
            "GRAPH_CHECKPOINT_LEASE_FENCED"
        );
        assert_eq!(
            code(running().complete_step(StepArgs {
                expected_revision: 1,
                scope: &foreign_scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: None
            })),
            "GRAPH_CHECKPOINT_SCOPE_MISMATCH"
        );
        assert_eq!(
            code(running().complete_step(StepArgs {
                expected_revision: 0,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: None
            })),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
        assert_eq!(
            code(running().complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "has space",
                key: "k1",
                output: "done",
                next_node: None
            })),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        assert_eq!(
            code(running().complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("has space")
            })),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
    }

    #[test]
    fn complete_step_rejects_next_node_already_completed() {
        let state = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("u"),
            })
            .unwrap();
        assert_eq!(
            code(state.complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope(),
                lease_generation: 1,
                node_id: "u",
                key: "k2",
                output: "done",
                next_node: Some("t")
            })),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
    }

    #[test]
    fn finish_is_terminal_and_replays_with_same_key() {
        let applied = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: None,
            })
            .unwrap()
            .finish(2, &scope(), 1, "fin")
            .unwrap();
        assert_eq!(applied.status(), CheckpointStatus::Finished);
        assert!(applied.is_finished());
        assert_eq!(applied.revision(), 3);
        assert_eq!(applied.current_node(), None);
        assert_eq!(applied.finish_key(), Some("fin"));
        assert_eq!(applied.finish(2, &scope(), 1, "fin").unwrap(), applied);
        assert_eq!(
            code(applied.finish(3, &scope(), 1, "other")),
            "GRAPH_CHECKPOINT_TERMINATED"
        );
        assert_eq!(
            code(applied.complete_step(StepArgs {
                expected_revision: 3,
                scope: &scope(),
                lease_generation: 1,
                node_id: "u",
                key: "k2",
                output: "done",
                next_node: None
            })),
            "GRAPH_CHECKPOINT_TERMINATED"
        );
        assert_eq!(
            code(applied.acquire_lease(3, &scope())),
            "GRAPH_CHECKPOINT_TERMINATED"
        );
        assert_eq!(
            code(running().finish(1, &scope(), 9, "fin")),
            "GRAPH_CHECKPOINT_LEASE_FENCED"
        );
        assert_eq!(
            code(running().finish(1, &foreign_scope(), 1, "fin")),
            "GRAPH_CHECKPOINT_SCOPE_MISMATCH"
        );
        assert_eq!(
            code(waiting().finish(0, &scope(), 0, "fin")),
            "GRAPH_CHECKPOINT_NOT_RUNNING"
        );
    }

    #[test]
    fn release_returns_to_waiting_and_reacquire_fences_old_lease() {
        let released = running().release_lease(1, &scope(), 1).unwrap();
        assert_eq!(released.status(), CheckpointStatus::Waiting);
        assert_eq!(released.revision(), 2);
        assert_eq!(released.lease_generation(), 1);
        assert_eq!(released.release_lease(2, &scope(), 1).unwrap(), released);
        let reacquired = released.acquire_lease(2, &scope()).unwrap();
        assert_eq!(reacquired.status(), CheckpointStatus::Running);
        assert_eq!(reacquired.revision(), 3);
        assert_eq!(reacquired.lease_generation(), 2);
        assert_eq!(
            code(reacquired.complete_step(StepArgs {
                expected_revision: 3,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: None
            })),
            "GRAPH_CHECKPOINT_LEASE_FENCED"
        );
        assert_eq!(
            code(released.release_lease(2, &scope(), 9)),
            "GRAPH_CHECKPOINT_LEASE_FENCED"
        );
    }

    #[test]
    fn release_replay_with_stale_revision_is_idempotent() {
        let released = running().release_lease(1, &scope(), 1).unwrap();
        assert_eq!(released.release_lease(1, &scope(), 1).unwrap(), released);
        assert_eq!(released.release_lease(0, &scope(), 1).unwrap(), released);
        assert_eq!(
            code(released.release_lease(1, &scope(), 9)),
            "GRAPH_CHECKPOINT_LEASE_FENCED"
        );
        assert_eq!(
            code(running().release_lease(9, &scope(), 1)),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
    }

    #[test]
    fn resume_after_restart_keeps_completed_steps_without_replay() {
        let crashed = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("u"),
            })
            .unwrap();
        assert_eq!(
            code(crashed.resume()),
            "GRAPH_CHECKPOINT_RECONCILIATION_REQUIRED"
        );
        let resumed = crashed.release_lease(2, &scope(), 1).unwrap().resume().unwrap();
        assert_eq!(resumed.status(), CheckpointStatus::Waiting);
        assert_eq!(resumed.revision(), 3);
        assert_eq!(resumed.lease_generation(), 1);
        assert_eq!(resumed.current_node(), Some("u"));
        assert_eq!(resumed.step_output("t"), Some("done"));
        assert_eq!(resumed.resume().unwrap(), resumed);
        let reacquired = resumed.acquire_lease(3, &scope()).unwrap();
        assert_eq!(reacquired.lease_generation(), 2);
        assert_eq!(reacquired.revision(), 4);
        let replayed = reacquired
            .complete_step(StepArgs {
                expected_revision: 0,
                scope: &scope(),
                lease_generation: 2,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("u"),
            })
            .unwrap();
        assert_eq!(replayed, reacquired);
        assert_eq!(replayed.steps().len(), 1);
        let next = replayed
            .complete_step(StepArgs {
                expected_revision: 4,
                scope: &scope(),
                lease_generation: 2,
                node_id: "u",
                key: "k2",
                output: "done",
                next_node: None,
            })
            .unwrap();
        assert_eq!(next.revision(), 5);
        assert_eq!(next.steps().len(), 2);
        assert_eq!(
            code(reacquired.complete_step(StepArgs {
                expected_revision: 4,
                scope: &scope(),
                lease_generation: 1,
                node_id: "u",
                key: "k2",
                output: "done",
                next_node: None
            })),
            "GRAPH_CHECKPOINT_LEASE_FENCED"
        );
    }

    #[test]
    fn durable_release_then_acquire_retains_resolved_and_denies_unresolved_resume() {
        let crashed = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("u"),
            })
            .unwrap();
        let released = crashed.release_lease(2, &scope(), 1).unwrap();
        let durable = CheckpointState::parse(&released.encode().unwrap()).unwrap();
        assert_eq!(durable, released);
        assert_eq!(durable.step_output("t"), Some("done"));
        assert_eq!(durable.current_node(), Some("u"));
        let reacquired = durable.acquire_lease(3, &scope()).unwrap();
        assert_eq!(reacquired.status(), CheckpointStatus::Running);
        assert_eq!(reacquired.revision(), 4);
        assert_eq!(reacquired.lease_generation(), 2);
        assert_eq!(reacquired.steps().len(), 1);
        assert_eq!(reacquired.step_output("t"), Some("done"));
        assert_eq!(reacquired.current_node(), Some("u"));
        assert!(released.preserves_history_of(&crashed));
        assert!(reacquired.preserves_history_of(&crashed));
        assert!(reacquired.preserves_history_of(&released));
        assert_eq!(
            code(reacquired.resume()),
            "GRAPH_CHECKPOINT_RECONCILIATION_REQUIRED"
        );
        assert_eq!(
            code(reacquired.resume_for(&document())),
            "GRAPH_CHECKPOINT_RECONCILIATION_REQUIRED"
        );
        let settled = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: None,
            })
            .unwrap();
        let settled_released = settled.release_lease(2, &scope(), 1).unwrap();
        let settled_durable =
            CheckpointState::parse(&settled_released.encode().unwrap()).unwrap();
        assert_eq!(settled_durable, settled_released);
        let settled_reacquired = settled_durable.acquire_lease(3, &scope()).unwrap();
        assert_eq!(settled_reacquired.step_output("t"), Some("done"));
        assert_eq!(settled_reacquired.current_node(), None);
        let settled_resumed = settled_reacquired.resume().unwrap();
        assert_eq!(settled_resumed.status(), CheckpointStatus::Waiting);
        assert_eq!(settled_resumed.step_output("t"), Some("done"));
        assert!(settled_reacquired.preserves_history_of(&settled));
        assert!(settled_resumed.preserves_history_of(&settled));
    }

    #[test]
    fn resume_rejects_pending_step_until_outcome_reconciled() {
        assert_eq!(
            code(running().resume()),
            "GRAPH_CHECKPOINT_RECONCILIATION_REQUIRED"
        );
        assert_eq!(
            code(running().resume_for(&document())),
            "GRAPH_CHECKPOINT_RECONCILIATION_REQUIRED"
        );
        let persisted = CheckpointState::parse(&running().encode().unwrap()).unwrap();
        assert_eq!(persisted, running());
        assert_eq!(persisted.status(), CheckpointStatus::Running);
        assert_eq!(
            code(persisted.resume()),
            "GRAPH_CHECKPOINT_RECONCILIATION_REQUIRED"
        );
        assert_eq!(
            persisted.release_lease(1, &scope(), 1).unwrap().status(),
            CheckpointStatus::Waiting
        );
        let mut demoted = running();
        demoted.status = CheckpointStatus::Waiting;
        assert!(!demoted.preserves_history_of(&running()));
        let settled = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: None,
            })
            .unwrap();
        assert_eq!(settled.resume().unwrap().status(), CheckpointStatus::Waiting);
        let released = running().release_lease(1, &scope(), 1).unwrap();
        assert_eq!(released.resume().unwrap(), released);
        assert_eq!(waiting().resume().unwrap(), waiting());
    }

    #[test]
    fn parse_round_trips_waiting_and_finished_and_preserves_running() {
        let waiting_state = waiting()
            .acquire_lease(0, &scope())
            .unwrap()
            .release_lease(1, &scope(), 1)
            .unwrap();
        assert_eq!(
            CheckpointState::parse(&waiting_state.encode().unwrap()).unwrap(),
            waiting_state
        );
        let finished = running().finish(1, &scope(), 1, "fin").unwrap();
        assert_eq!(
            CheckpointState::parse(&finished.encode().unwrap()).unwrap(),
            finished
        );
        assert_eq!(
            CheckpointState::parse(&running().encode().unwrap()).unwrap(),
            running()
        );
        let idle = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: None,
            })
            .unwrap();
        let parsed = CheckpointState::parse(&idle.encode().unwrap()).unwrap();
        assert_eq!(parsed.status(), CheckpointStatus::Running);
        assert_eq!(parsed, idle);
        assert_eq!(parsed.resume().unwrap(), idle.resume().unwrap());
        assert_eq!(parsed.revision(), 2);
        assert_eq!(parsed.lease_generation(), 1);
    }

    #[test]
    fn parse_rejects_malformed_unknown_and_future_states() {
        assert_eq!(
            code(CheckpointState::parse("{}")),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        assert_eq!(
            code(CheckpointState::parse("not json")),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        let extra = waiting()
            .encode()
            .unwrap()
            .replacen('{', "{\"surprise\":true,", 1);
        assert_eq!(
            code(CheckpointState::parse(&extra)),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        let future = waiting()
            .encode()
            .unwrap()
            .replace("\"version\":1", "\"version\":99");
        assert_eq!(
            code(CheckpointState::parse(&future)),
            "GRAPH_VERSION_UNSUPPORTED"
        );
        let missing = waiting().encode().unwrap().replace(
            "\"finishKey\":null",
            "\"finishKey\":null,\"finishKey\":null",
        );
        assert_eq!(
            code(CheckpointState::parse(&missing)),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
    }

    #[test]
    fn resume_rejects_forged_states() {
        let mut unsorted = waiting();
        unsorted.steps = vec![receipt("u", "k2", "x"), receipt("t", "k1", "x")];
        unsorted.current_node = Some("v".to_owned());
        assert_eq!(code(unsorted.resume()), "GRAPH_CHECKPOINT_STATE_INVALID");
        let mut duplicate_keys = waiting();
        duplicate_keys.steps = vec![receipt("t", "k1", "x"), receipt("u", "k1", "x")];
        duplicate_keys.current_node = Some("v".to_owned());
        assert_eq!(
            code(duplicate_keys.resume()),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        let mut current_completed = waiting();
        current_completed.steps = vec![receipt("t", "k1", "x")];
        assert_eq!(
            code(current_completed.resume()),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        let mut running_gen_zero = waiting();
        running_gen_zero.status = CheckpointStatus::Running;
        assert_eq!(
            code(running_gen_zero.resume()),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        let mut finished_no_key = waiting();
        finished_no_key.status = CheckpointStatus::Finished;
        finished_no_key.lease_generation = 1;
        assert_eq!(
            code(finished_no_key.resume()),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        let mut waiting_with_key = waiting();
        waiting_with_key.finish_key = Some("fin".to_owned());
        assert_eq!(
            code(waiting_with_key.resume()),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        let mut bad_pin = waiting();
        bad_pin.pin.graph_schema_version = 99;
        assert_eq!(code(bad_pin.resume()), "GRAPH_CHECKPOINT_STATE_INVALID");
        let mut oversized = waiting();
        oversized.steps = vec![receipt("t", "k1", &"x".repeat(MAX_OUTPUT_CHARS + 1))];
        oversized.current_node = Some("u".to_owned());
        assert_eq!(code(oversized.resume()), "GRAPH_CHECKPOINT_STATE_INVALID");
        assert_eq!(
            code(oversized.acquire_lease(0, &scope())),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        let mut stale_version = waiting();
        stale_version.version = SCHEMA_VERSION + 1;
        assert_eq!(code(stale_version.resume()), "GRAPH_VERSION_UNSUPPORTED");
    }

    #[test]
    fn pin_mismatch_is_rejected_against_document() {
        let state = waiting();
        state.verify_document(&document()).unwrap();
        state.resume_for(&document()).unwrap();
        let mut changed = document();
        changed.schema_version = GRAPH_SCHEMA_VERSION + 1;
        assert_eq!(
            code(state.verify_document(&changed)),
            "GRAPH_CHECKPOINT_PIN_MISMATCH"
        );
        assert_eq!(
            code(state.resume_for(&changed)),
            "GRAPH_CHECKPOINT_PIN_MISMATCH"
        );
    }

    #[test]
    fn acquire_overflow_is_rejected_without_wrapping() {
        let mut forged = waiting();
        forged.revision = u64::MAX;
        assert_eq!(
            code(forged.acquire_lease(u64::MAX, &scope())),
            "GRAPH_CHECKPOINT_OVERFLOW"
        );
        let mut forged_generation = waiting();
        forged_generation.lease_generation = u64::MAX;
        assert_eq!(
            code(forged_generation.acquire_lease(0, &scope())),
            "GRAPH_CHECKPOINT_OVERFLOW"
        );
    }

    #[test]
    fn complete_step_rejects_oversized_and_nul_output() {
        let oversized = "x".repeat(MAX_OUTPUT_CHARS + 1);
        assert_eq!(
            code(running().complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: &oversized,
                next_node: None
            })),
            "GRAPH_CHECKPOINT_OUTPUT_INVALID"
        );
        assert_eq!(
            code(running().complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "a\0b",
                next_node: None
            })),
            "GRAPH_CHECKPOINT_OUTPUT_INVALID"
        );
        let exact = "x".repeat(MAX_OUTPUT_CHARS);
        let state = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: &exact,
                next_node: None,
            })
            .unwrap();
        assert_eq!(state.step_output("t").unwrap().len(), MAX_OUTPUT_CHARS);
    }

    #[test]
    fn stored_output_total_is_capped() {
        let block = "x".repeat(MAX_OUTPUT_CHARS);
        let mut state = running();
        for index in 0..16 {
            state = state
                .complete_step(StepArgs {
                    expected_revision: state.revision(),
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: &format!("n{index:02}"),
                    key: &format!("k{index}"),
                    output: &block,
                    next_node: Some("z"),
                })
                .unwrap();
        }
        assert_eq!(state.steps().len(), 16);
        assert_eq!(
            code(state.complete_step(StepArgs {
                expected_revision: 17,
                scope: &scope(),
                lease_generation: 1,
                node_id: "n16",
                key: "k16",
                output: &block,
                next_node: None
            })),
            "GRAPH_CHECKPOINT_OUTPUT_INVALID"
        );
    }

    #[test]
    fn step_count_is_capped() {
        let mut state = running();
        for index in 0..MAX_STEPS {
            state = state
                .complete_step(StepArgs {
                    expected_revision: state.revision(),
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: &format!("n{index:03}"),
                    key: &format!("k{index}"),
                    output: "",
                    next_node: None,
                })
                .unwrap();
        }
        assert_eq!(
            code(state.complete_step(StepArgs {
                expected_revision: 513,
                scope: &scope(),
                lease_generation: 1,
                node_id: "z9",
                key: "k-last",
                output: "",
                next_node: None
            })),
            "GRAPH_CHECKPOINT_LIMIT_INVALID"
        );
    }

    #[test]
    fn loop_advance_spends_budget_and_replays_idempotently() {
        let state = running().add_loop(1, &scope(), 1, "loop-1", 2).unwrap();
        assert_eq!(state.revision(), 2);
        let entry = state.loop_state("loop-1").unwrap();
        assert_eq!(entry.iteration(), 0);
        assert_eq!(entry.status(), LoopStatus::Active);
        assert_eq!(entry.remaining(), 2);
        let stepped = state.advance_loop(2, &scope(), 1, "loop-1", "a1").unwrap();
        assert_eq!(stepped.revision(), 3);
        assert_eq!(stepped.loop_state("loop-1").unwrap().iteration(), 1);
        assert_eq!(
            stepped
                .advance_loop(0, &scope(), 1, "loop-1", "a1")
                .unwrap(),
            stepped
        );
        let spent = stepped
            .advance_loop(3, &scope(), 1, "loop-1", "a2")
            .unwrap();
        assert_eq!(spent.loop_state("loop-1").unwrap().iteration(), 2);
        assert_eq!(
            spent.loop_state("loop-1").unwrap().status(),
            LoopStatus::Exhausted
        );
        assert_eq!(
            code(spent.advance_loop(4, &scope(), 1, "loop-1", "a3")),
            "GRAPH_LOOP_TERMINATED"
        );
    }

    #[test]
    fn loop_complete_terminates_and_cross_operation_key_conflicts() {
        let state = running()
            .add_loop(1, &scope(), 1, "loop-1", 3)
            .unwrap()
            .advance_loop(2, &scope(), 1, "loop-1", "a1")
            .unwrap();
        assert_eq!(
            code(state.complete_loop(3, &scope(), 1, "loop-1", "a1")),
            "GRAPH_LOOP_REVISION_CONFLICT"
        );
        let done = state.complete_loop(3, &scope(), 1, "loop-1", "c1").unwrap();
        assert_eq!(done.revision(), 4);
        assert_eq!(
            done.loop_state("loop-1").unwrap().status(),
            LoopStatus::Completed
        );
        assert_eq!(
            done.complete_loop(0, &scope(), 1, "loop-1", "c1").unwrap(),
            done
        );
        assert_eq!(
            code(done.advance_loop(4, &scope(), 1, "loop-1", "a2")),
            "GRAPH_LOOP_TERMINATED"
        );
    }

    #[test]
    fn loop_operations_require_lease_scope_revision_and_registration() {
        assert_eq!(
            code(waiting().add_loop(0, &scope(), 0, "loop-1", 3)),
            "GRAPH_CHECKPOINT_NOT_RUNNING"
        );
        let state = running().add_loop(1, &scope(), 1, "loop-1", 3).unwrap();
        assert_eq!(
            code(state.add_loop(2, &scope(), 1, "loop-1", 3)),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
        assert_eq!(
            code(running().add_loop(1, &scope(), 1, "loop-1", 0)),
            "GRAPH_LOOP_LIMIT_INVALID"
        );
        assert_eq!(
            code(state.advance_loop(2, &scope(), 9, "loop-1", "a1")),
            "GRAPH_CHECKPOINT_LEASE_FENCED"
        );
        assert_eq!(
            code(state.advance_loop(2, &foreign_scope(), 1, "loop-1", "a1")),
            "GRAPH_CHECKPOINT_SCOPE_MISMATCH"
        );
        assert_eq!(
            code(state.advance_loop(0, &scope(), 1, "loop-1", "a1")),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
        assert_eq!(
            code(state.advance_loop(2, &scope(), 1, "ghost", "a1")),
            "GRAPH_CHECKPOINT_LOOP_UNKNOWN"
        );
        assert_eq!(state.loop_state("ghost"), None);
        assert_eq!(state.loops().len(), 1);
    }

    #[test]
    fn loop_count_is_capped_and_loops_survive_restart() {
        let mut state = running();
        for index in 0..MAX_LOOPS {
            state = state
                .add_loop(state.revision(), &scope(), 1, &format!("l{index:02}"), 3)
                .unwrap();
        }
        assert_eq!(
            code(state.add_loop(state.revision(), &scope(), 1, "l64", 3)),
            "GRAPH_CHECKPOINT_LIMIT_INVALID"
        );
        let stepped = running()
            .add_loop(1, &scope(), 1, "loop-1", 3)
            .unwrap()
            .advance_loop(2, &scope(), 1, "loop-1", "a1")
            .unwrap();
        let released = stepped.release_lease(3, &scope(), 1).unwrap();
        let parsed = CheckpointState::parse(&released.encode().unwrap()).unwrap();
        assert_eq!(parsed.status(), CheckpointStatus::Waiting);
        assert_eq!(parsed.loop_state("loop-1").unwrap().iteration(), 1);
        assert_eq!(parsed.loop_state("loop-1").unwrap().remaining(), 2);
    }

    #[test]
    fn parse_rejects_duplicate_loops() {
        let entry = r#"{"version":1,"loopId":"l","iteration":0,"limit":3,"revision":0,"status":"active","lastKey":null,"lastOperation":null}"#;
        let duplicated = format!(
            r#"{{"version":1,"scope":{{"tenantId":"tenant-1","runId":"run-1"}},"pin":{{"graphId":"graph-1","graphRevision":7,"graphSchemaVersion":1}},"status":"waiting","revision":0,"leaseGeneration":0,"currentNode":"t","steps":[],"loops":[{entry},{entry}],"finishKey":null}}"#
        );
        assert_eq!(
            code(CheckpointState::parse(&duplicated)),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        let single = format!(
            r#"{{"version":1,"scope":{{"tenantId":"tenant-1","runId":"run-1"}},"pin":{{"graphId":"graph-1","graphRevision":7,"graphSchemaVersion":1}},"status":"waiting","revision":0,"leaseGeneration":0,"currentNode":"t","steps":[],"loops":[{entry}],"finishKey":null}}"#
        );
        let parsed = CheckpointState::parse(&single).unwrap();
        assert_eq!(parsed.loops().len(), 1);
        assert_eq!(parsed.loop_state("l").unwrap().limit(), 3);
    }

    #[test]
    fn unicode_output_round_trips_through_persisted_state() {
        let state = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "héllo→✓",
                next_node: Some("u"),
            })
            .unwrap();
        let released = state.release_lease(2, &scope(), 1).unwrap();
        let parsed = CheckpointState::parse(&released.encode().unwrap()).unwrap();
        assert_eq!(parsed.status(), CheckpointStatus::Waiting);
        assert_eq!(parsed.step_output("t"), Some("héllo→✓"));
        assert_eq!(parsed.current_node(), Some("u"));
    }

    #[test]
    fn parse_unsorted_migrated_receipts_keep_replay_identity_and_history() {
        let mut state = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "u",
                key: "k2",
                output: "out-u",
                next_node: Some("t"),
            })
            .unwrap();
        state = state
            .complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "out-t",
                next_node: Some("v"),
            })
            .unwrap();
        let canonical = state.release_lease(3, &scope(), 1).unwrap();
        let mut value: serde_json::Value =
            serde_json::from_str(&canonical.encode().unwrap()).unwrap();
        value["steps"].as_array_mut().unwrap().reverse();
        let parsed = CheckpointState::parse(&value.to_string()).unwrap();
        assert_eq!(parsed, canonical);
        assert_eq!(parsed.encode().unwrap(), canonical.encode().unwrap());
        assert_eq!(parsed.steps().len(), 2);
        assert!(
            canonical
                .steps()
                .iter()
                .all(|step| parsed.steps().contains(step))
        );
        assert_eq!(parsed.steps()[0].node_id(), "t");
        assert_eq!(parsed.steps()[0].key(), "k1");
        assert_eq!(parsed.steps()[0].output(), "out-t");
        assert_eq!(parsed.steps()[1].node_id(), "u");
        assert_eq!(parsed.steps()[1].key(), "k2");
        assert_eq!(parsed.steps()[1].output(), "out-u");
        let leased = parsed.acquire_lease(4, &scope()).unwrap();
        assert_eq!(
            leased
                .complete_step(StepArgs {
                    expected_revision: 0,
                    scope: &scope(),
                    lease_generation: 2,
                    node_id: "t",
                    key: "k1",
                    output: "out-t",
                    next_node: Some("v")
                })
                .unwrap(),
            leased
        );
        assert_eq!(
            leased
                .complete_step(StepArgs {
                    expected_revision: 0,
                    scope: &scope(),
                    lease_generation: 2,
                    node_id: "u",
                    key: "k2",
                    output: "out-u",
                    next_node: Some("t")
                })
                .unwrap(),
            leased
        );
        assert_eq!(
            code(leased.complete_step(StepArgs {
                expected_revision: 5,
                scope: &scope(),
                lease_generation: 2,
                node_id: "t",
                key: "k1",
                output: "tampered",
                next_node: Some("v")
            })),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
        assert_eq!(
            code(leased.complete_step(StepArgs {
                expected_revision: 5,
                scope: &scope(),
                lease_generation: 2,
                node_id: "u",
                key: "k1",
                output: "out-u",
                next_node: Some("t")
            })),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
        let mut duplicated = value;
        duplicated["steps"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"nodeId": "t", "key": "k1", "output": "out-t"}));
        assert_eq!(
            code(CheckpointState::parse(&duplicated.to_string())),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
    }

    fn subflow_document() -> GraphDocument {
        GraphDocument::new(
            vec![
                GraphNode {
                    id: "s".into(),
                    kind: NodeKind::Start,
                    label: None,
                    config: None,
                },
                GraphNode {
                    id: "sub".into(),
                    kind: NodeKind::Subflow,
                    label: None,
                    config: Some(serde_json::json!({
                        "workflowId": "w-child",
                        "version": 1,
                        "digest": "a".repeat(64),
                    })),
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
                    to: "sub".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
                GraphEdge {
                    id: "e2".into(),
                    from: "sub".into(),
                    to: "e".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
            ],
        )
        .unwrap()
    }

    fn subflow_proof(document: &GraphDocument, output: &str) -> SubflowProof {
        SubflowProof::new(document.subflow_pin("sub").unwrap(), output).unwrap()
    }

    fn subflow_running() -> CheckpointState {
        let pin = GraphPin::from_document("graph-1", 7, &subflow_document()).unwrap();
        CheckpointState::new(scope(), pin, "sub")
            .unwrap()
            .acquire_lease(0, &scope())
            .unwrap()
    }

    #[test]
    fn subflow_requires_child_completion_via_dedicated_transition() {
        let document = subflow_document();
        let state = subflow_running();
        assert_eq!(
            code(state.complete_step_for(
                &document,
                StepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "sub",
                    key: "k1",
                    output: "done",
                    next_node: Some("e")
                }
            )),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        assert_eq!(
            code(state.finish_for(&document, 1, &scope(), 1, "fin")),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        let proof = subflow_proof(&document, "done");
        let done = state
            .complete_subflow_step(
                &document,
                SubflowStepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "sub",
                    key: "k1",
                    proof: &proof,
                    next_node: Some("e"),
                },
            )
            .unwrap();
        assert_eq!(done.revision(), 2);
        assert_eq!(done.current_node(), Some("e"));
        assert!(done.is_completed("sub"));
        let stored = format!("subflow:{}:k1", "a".repeat(64));
        assert_eq!(done.step_output("sub"), Some(stored.as_str()));
        assert_ne!(done.step_output("sub"), Some("done"));
        assert_eq!(
            done.complete_subflow_step(
                &document,
                SubflowStepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "sub",
                    key: "k1",
                    proof: &proof,
                    next_node: Some("e")
                }
            )
            .unwrap(),
            done
        );
        let finished = done.finish_for(&document, 2, &scope(), 1, "fin").unwrap();
        assert!(finished.is_finished());
        assert_eq!(finished.finish_key(), Some("fin"));
    }

    #[test]
    fn subflow_transition_rejects_non_subflow_non_current_and_pin_drift() {
        let document = subflow_document();
        let state = subflow_running();
        let proof = subflow_proof(&document, "done");
        assert_eq!(
            code(state.complete_subflow_step(
                &document,
                SubflowStepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "e",
                    key: "k1",
                    proof: &proof,
                    next_node: None
                }
            )),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        assert_eq!(
            code(state.complete_subflow_step(
                &document,
                SubflowStepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "ghost",
                    key: "k1",
                    proof: &proof,
                    next_node: None
                }
            )),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        let pin = GraphPin::from_document("graph-1", 7, &document).unwrap();
        let elsewhere = CheckpointState::new(scope(), pin, "e")
            .unwrap()
            .acquire_lease(0, &scope())
            .unwrap();
        assert_eq!(
            code(elsewhere.complete_subflow_step(
                &document,
                SubflowStepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "sub",
                    key: "k1",
                    proof: &proof,
                    next_node: None
                }
            )),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        let mut changed = subflow_document();
        changed.schema_version = GRAPH_SCHEMA_VERSION + 1;
        assert_eq!(
            code(state.complete_subflow_step(
                &changed,
                SubflowStepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "sub",
                    key: "k1",
                    proof: &proof,
                    next_node: Some("e")
                }
            )),
            "GRAPH_CHECKPOINT_PIN_MISMATCH"
        );
        assert_eq!(
            code(state.complete_step_for(
                &changed,
                StepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "sub",
                    key: "k1",
                    output: "done",
                    next_node: Some("e")
                }
            )),
            "GRAPH_CHECKPOINT_PIN_MISMATCH"
        );
        assert_eq!(
            code(state.finish_for(&changed, 1, &scope(), 1, "fin")),
            "GRAPH_CHECKPOINT_PIN_MISMATCH"
        );
    }

    #[test]
    fn subflow_proof_pin_drift_is_rejected() {
        let document = subflow_document();
        let state = subflow_running();
        let base = document.subflow_pin("sub").unwrap();
        for drifted in [
            SubflowPin {
                workflow_id: "w-other".into(),
                ..base.clone()
            },
            SubflowPin {
                version: 2,
                ..base.clone()
            },
            SubflowPin {
                digest: "b".repeat(64),
                ..base.clone()
            },
        ] {
            let proof = SubflowProof::new(drifted, "done").unwrap();
            assert_eq!(
                code(state.complete_subflow_step(
                    &document,
                    SubflowStepArgs {
                        expected_revision: 1,
                        scope: &scope(),
                        lease_generation: 1,
                        node_id: "sub",
                        key: "k1",
                        proof: &proof,
                        next_node: Some("e")
                    }
                )),
                "GRAPH_CHECKPOINT_PIN_MISMATCH"
            );
        }
        let proof = subflow_proof(&document, "done");
        let mut drifted_document = subflow_document();
        drifted_document
            .nodes
            .iter_mut()
            .find(|node| node.id == "sub")
            .unwrap()
            .config = Some(serde_json::json!({
            "workflowId": "w-child",
            "version": 1,
            "digest": "b".repeat(64),
        }));
        assert_eq!(
            code(state.complete_subflow_step(
                &drifted_document,
                SubflowStepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "sub",
                    key: "k1",
                    proof: &proof,
                    next_node: Some("e")
                }
            )),
            "GRAPH_CHECKPOINT_PIN_MISMATCH"
        );
        let mut unpinned = subflow_document();
        unpinned
            .nodes
            .iter_mut()
            .find(|node| node.id == "sub")
            .unwrap()
            .config = None;
        assert_eq!(
            code(state.complete_subflow_step(
                &unpinned,
                SubflowStepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "sub",
                    key: "k1",
                    proof: &proof,
                    next_node: Some("e")
                }
            )),
            "GRAPH_CHECKPOINT_PIN_MISMATCH"
        );
        assert_eq!(state.steps().len(), 0);
    }

    #[test]
    fn complete_step_for_rejects_spoofed_nodes() {
        let document = document();
        let state = running();
        assert_eq!(
            code(state.complete_step_for(
                &document,
                StepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "e",
                    key: "k1",
                    output: "done",
                    next_node: None
                }
            )),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        assert_eq!(
            code(state.complete_step_for(
                &document,
                StepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "ghost",
                    key: "k1",
                    output: "done",
                    next_node: None
                }
            )),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        assert_eq!(
            code(state.complete_step_for(
                &document,
                StepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "t",
                    key: "k1",
                    output: "done",
                    next_node: Some("ghost")
                }
            )),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        let done = state
            .complete_step_for(
                &document,
                StepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "t",
                    key: "k1",
                    output: "done",
                    next_node: Some("e"),
                },
            )
            .unwrap();
        assert_eq!(done.revision(), 2);
        assert_eq!(done.current_node(), Some("e"));
        assert_eq!(
            done.complete_step_for(
                &document,
                StepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "t",
                    key: "k1",
                    output: "done",
                    next_node: Some("e")
                }
            )
            .unwrap(),
            done
        );
        assert_eq!(
            code(done.complete_step_for(
                &document,
                StepArgs {
                    expected_revision: 2,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "t",
                    key: "k2",
                    output: "done",
                    next_node: Some("e")
                }
            )),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
    }

    #[test]
    fn subflow_replay_requires_persisted_durable_key() {
        let document = subflow_document();
        let state = subflow_running();
        let proof = subflow_proof(&document, "done");
        let done = state
            .complete_subflow_step(
                &document,
                SubflowStepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "sub",
                    key: "k1",
                    proof: &proof,
                    next_node: Some("e"),
                },
            )
            .unwrap();
        assert_eq!(
            done.complete_subflow_step(
                &document,
                SubflowStepArgs {
                    expected_revision: 1,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "sub",
                    key: "k1",
                    proof: &proof,
                    next_node: Some("e")
                }
            )
            .unwrap(),
            done
        );
        assert_eq!(
            code(done.complete_subflow_step(
                &document,
                SubflowStepArgs {
                    expected_revision: 2,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "sub",
                    key: "k2",
                    proof: &proof,
                    next_node: Some("e")
                }
            )),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
        assert_eq!(
            code(done.complete_subflow_step(
                &document,
                SubflowStepArgs {
                    expected_revision: 2,
                    scope: &scope(),
                    lease_generation: 1,
                    node_id: "sub",
                    key: "k1",
                    proof: &proof,
                    next_node: Some("ghost")
                }
            )),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
    }

    #[test]
    fn finish_for_rejects_pending_or_unknown_current() {
        let document = document();
        assert_eq!(
            code(running().finish_for(&document, 1, &scope(), 1, "fin")),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        let ghost_current = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("ghost"),
            })
            .unwrap();
        assert_eq!(
            code(ghost_current.finish_for(&document, 2, &scope(), 1, "fin")),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        let at_end = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("e"),
            })
            .unwrap();
        let finished = at_end.finish_for(&document, 2, &scope(), 1, "fin").unwrap();
        assert!(finished.is_finished());
        let cleared = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: None,
            })
            .unwrap();
        assert!(
            cleared
                .finish_for(&document, 2, &scope(), 1, "fin")
                .unwrap()
                .is_finished()
        );
    }

    #[test]
    fn restore_rejects_zero_graph_revision_pin() {
        assert_eq!(
            code(GraphPin::from_document("graph-1", 0, &document())),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        let mut forged = waiting();
        forged.pin.graph_revision = 0;
        assert_eq!(code(forged.resume()), "GRAPH_CHECKPOINT_STATE_INVALID");
        assert_eq!(
            code(forged.resume_for(&document())),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        let tampered = waiting()
            .encode()
            .unwrap()
            .replace("\"graphRevision\":7", "\"graphRevision\":0");
        assert_eq!(
            code(CheckpointState::parse(&tampered)),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
    }

    #[test]
    fn restore_rejects_revision_below_recorded_progress() {
        let applied = running()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "done",
                next_node: Some("u"),
            })
            .unwrap();
        assert_eq!(applied.revision(), 2);
        assert_eq!(
            code(applied.resume()),
            "GRAPH_CHECKPOINT_RECONCILIATION_REQUIRED"
        );
        let mut rolled_back = applied.clone();
        rolled_back.revision = 0;
        assert_eq!(code(rolled_back.resume()), "GRAPH_CHECKPOINT_STATE_INVALID");
        let tampered = applied
            .encode()
            .unwrap()
            .replace("\"revision\":2", "\"revision\":0");
        assert_eq!(
            code(CheckpointState::parse(&tampered)),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        let looped = running()
            .add_loop(1, &scope(), 1, "loop-1", 3)
            .unwrap()
            .advance_loop(2, &scope(), 1, "loop-1", "a1")
            .unwrap();
        let mut loop_rolled_back = looped;
        loop_rolled_back.revision = 0;
        assert_eq!(
            code(loop_rolled_back.resume()),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
    }

    #[test]
    fn restore_rejects_missing_pending_node_without_completed_step() {
        let waiting_missing = waiting()
            .encode()
            .unwrap()
            .replace("\"currentNode\":\"t\"", "\"currentNode\":null");
        assert_eq!(
            code(CheckpointState::parse(&waiting_missing)),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        let running_missing = running()
            .encode()
            .unwrap()
            .replace("\"currentNode\":\"t\"", "\"currentNode\":null");
        assert_eq!(
            code(CheckpointState::parse(&running_missing)),
            "GRAPH_CHECKPOINT_STATE_INVALID"
        );
        let mut missing = waiting();
        missing.current_node = None;
        assert_eq!(code(missing.resume()), "GRAPH_CHECKPOINT_STATE_INVALID");
    }

    fn history_pair() -> (CheckpointState, CheckpointState) {
        let prior = running().add_loop(1, &scope(), 1, "loop-1", 3).unwrap();
        let mut next = prior
            .complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "o1",
                next_node: Some("u"),
            })
            .unwrap();
        next = next.advance_loop(3, &scope(), 1, "loop-1", "lk1").unwrap();
        next = next.add_loop(4, &scope(), 1, "loop-2", 2).unwrap();
        next = next.advance_loop(5, &scope(), 1, "loop-2", "lk2").unwrap();
        next = next
            .complete_step(StepArgs {
                expected_revision: 6,
                scope: &scope(),
                lease_generation: 1,
                node_id: "u",
                key: "k2",
                output: "o2",
                next_node: Some("e"),
            })
            .unwrap();
        (prior, next)
    }

    fn tampered(state: &CheckpointState, edit: impl Fn(&mut serde_json::Value)) -> CheckpointState {
        let mut value: serde_json::Value = serde_json::from_str(&state.encode().unwrap()).unwrap();
        if state.status() == CheckpointStatus::Running && state.current_node().is_some() {
            value["status"] = serde_json::Value::from("waiting");
        }
        edit(&mut value);
        CheckpointState::parse(&value.to_string()).unwrap()
    }

    #[test]
    fn preserves_history_accepts_multiple_steps_and_advanced_new_loop() {
        let (prior, next) = history_pair();
        assert!(next.preserves_history_of(&prior));
        assert!(prior.preserves_history_of(&prior));
        assert!(!prior.preserves_history_of(&next));
        let resumed = next.release_lease(7, &scope(), 1).unwrap().resume().unwrap();
        assert!(resumed.preserves_history_of(&prior));
    }

    #[test]
    fn preserves_history_accepts_migration_pin_change_then_progress() {
        let (prior, _) = history_pair();
        let migrated = tampered(&prior, |value| {
            value["pin"]["graphRevision"] = serde_json::Value::from(8);
            value["revision"] = serde_json::Value::from(3);
        });
        let leased = migrated.acquire_lease(3, &scope()).unwrap();
        let next = leased
            .complete_step(StepArgs {
                expected_revision: 4,
                scope: &scope(),
                lease_generation: 2,
                node_id: "t",
                key: "k1",
                output: "o1",
                next_node: Some("e"),
            })
            .unwrap();
        assert_eq!(next.pin().graph_revision(), 8);
        assert!(next.preserves_history_of(&prior));
    }

    #[test]
    fn preserves_history_rejects_receipt_and_loop_tamper() {
        let prior = running()
            .add_loop(1, &scope(), 1, "loop-1", 3)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "o1",
                next_node: Some("u"),
            })
            .unwrap();
        let mut next = prior.advance_loop(3, &scope(), 1, "loop-1", "lk1").unwrap();
        next = next.add_loop(4, &scope(), 1, "loop-2", 2).unwrap();
        next = next.advance_loop(5, &scope(), 1, "loop-2", "lk2").unwrap();
        next = next
            .complete_step(StepArgs {
                expected_revision: 6,
                scope: &scope(),
                lease_generation: 1,
                node_id: "u",
                key: "k2",
                output: "o2",
                next_node: Some("e"),
            })
            .unwrap();
        let dropped_step = tampered(&next, |value| {
            value["steps"]
                .as_array_mut()
                .unwrap()
                .retain(|step| step["nodeId"] != "t");
        });
        assert!(!dropped_step.preserves_history_of(&prior));
        let forged_output = tampered(&next, |value| {
            value["steps"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|step| step["nodeId"] == "t")
                .unwrap()["output"] = serde_json::Value::from("forged");
        });
        assert!(!forged_output.preserves_history_of(&prior));
        let dropped_loop = tampered(&next, |value| {
            value["loops"]
                .as_array_mut()
                .unwrap()
                .retain(|entry| entry["loopId"] != "loop-1");
        });
        assert!(!dropped_loop.preserves_history_of(&prior));
        let rewound_iteration = tampered(&next, |value| {
            value["loops"][0]["iteration"] = serde_json::Value::from(0);
        });
        assert!(!rewound_iteration.preserves_history_of(&prior));
        let rewound_loop_revision = tampered(&next, |value| {
            value["loops"][0]["revision"] = serde_json::Value::from(0);
        });
        assert!(!rewound_loop_revision.preserves_history_of(&prior));
        let changed_limit = tampered(&next, |value| {
            value["loops"][0]["limit"] = serde_json::Value::from(9);
        });
        assert!(!changed_limit.preserves_history_of(&prior));
    }

    #[test]
    fn preserves_history_rejects_scope_pin_and_revision_tamper() {
        let (prior, next) = history_pair();
        let foreign = tampered(&next, |value| {
            value["scope"]["tenantId"] = serde_json::Value::from("tenant-2");
        });
        assert!(!foreign.preserves_history_of(&prior));
        let other_graph = tampered(&next, |value| {
            value["pin"]["graphId"] = serde_json::Value::from("graph-2");
        });
        assert!(!other_graph.preserves_history_of(&prior));
        let high_prior = tampered(&prior, |value| {
            value["revision"] = serde_json::Value::from(6);
        });
        let low_next = tampered(&next, |value| {
            value["revision"] = serde_json::Value::from(5);
        });
        assert!(!low_next.preserves_history_of(&high_prior));
        let same_revision_step = tampered(&prior, |value| {
            value["currentNode"] = serde_json::Value::from("u");
            value["steps"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({"nodeId": "t", "key": "k1", "output": "o1"}));
        });
        assert!(!same_revision_step.preserves_history_of(&prior));
    }

    #[test]
    fn preserves_history_accepts_loop_completion_and_exhaustion_only() {
        let added = running().add_loop(1, &scope(), 1, "loop-1", 3).unwrap();
        let active = added.advance_loop(2, &scope(), 1, "loop-1", "lk1").unwrap();
        let completed = active
            .complete_loop(3, &scope(), 1, "loop-1", "lk2")
            .unwrap();
        assert!(completed.preserves_history_of(&active));
        assert!(completed.preserves_history_of(&completed));
        let mutated_completed = tampered(&completed, |value| {
            value["loops"][0]["iteration"] = serde_json::Value::from(2);
        });
        assert!(!mutated_completed.preserves_history_of(&completed));
        let uncompleted = tampered(&completed, |value| {
            value["loops"][0]["status"] = serde_json::Value::from("active");
            value["loops"][0]["lastOperation"] = serde_json::Value::from("advance");
        });
        assert!(!uncompleted.preserves_history_of(&completed));
        assert!(!uncompleted.preserves_history_of(&active));
        let added_once = running().add_loop(1, &scope(), 1, "loop-x", 1).unwrap();
        let exhausted = added_once
            .advance_loop(2, &scope(), 1, "loop-x", "lk1")
            .unwrap();
        assert!(exhausted.preserves_history_of(&added_once));
        let rewound_exhausted = tampered(&exhausted, |value| {
            value["loops"][0]["iteration"] = serde_json::Value::from(0);
        });
        assert!(!rewound_exhausted.preserves_history_of(&exhausted));
    }

    #[test]
    fn preserves_history_finished_prior_requires_exact_state() {
        let (prior, next) = {
            let pair = history_pair();
            let finished = pair.1.finish(7, &scope(), 1, "fin").unwrap();
            (pair.0, finished)
        };
        assert!(next.preserves_history_of(&prior));
        assert!(next.preserves_history_of(&next));
        let mutated = tampered(&next, |value| {
            value["loops"][0]["iteration"] = serde_json::Value::from(0);
        });
        assert!(!mutated.preserves_history_of(&next));
    }

    #[test]
    fn preserves_history_joint_budget_accepts_chained_progress_with_spare_revision() {
        let prior = running().add_loop(1, &scope(), 1, "loop-1", 3).unwrap();
        let stepped = prior.advance_loop(2, &scope(), 1, "loop-1", "lk1").unwrap();
        let next = stepped
            .complete_step(StepArgs {
                expected_revision: 3,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "o1",
                next_node: Some("u"),
            })
            .unwrap();
        assert!(next.preserves_history_of(&prior));
        let released = next.release_lease(4, &scope(), 1).unwrap();
        assert!(released.preserves_history_of(&prior));
        let migrated = tampered(&prior, |value| {
            value["pin"]["graphRevision"] = serde_json::Value::from(8);
            value["revision"] = serde_json::Value::from(3);
        });
        assert!(migrated.preserves_history_of(&prior));
        let base = running();
        let mut grown = base.add_loop(1, &scope(), 1, "loop-9", 9).unwrap();
        for index in 0..5 {
            grown = grown
                .advance_loop(
                    grown.revision(),
                    &scope(),
                    1,
                    "loop-9",
                    &format!("k{index}"),
                )
                .unwrap();
        }
        assert!(grown.preserves_history_of(&base));
    }

    #[test]
    fn preserves_history_joint_budget_rejects_double_spent_revision() {
        let prior = running().add_loop(1, &scope(), 1, "loop-1", 3).unwrap();
        let stepped = prior.advance_loop(2, &scope(), 1, "loop-1", "lk1").unwrap();
        let next = stepped
            .complete_step(StepArgs {
                expected_revision: 3,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "o1",
                next_node: Some("u"),
            })
            .unwrap();
        let double_spent = tampered(&next, |value| {
            value["revision"] = serde_json::Value::from(3);
        });
        assert!(!double_spent.preserves_history_of(&prior));
        let loop_jump = tampered(&prior, |value| {
            value["loops"][0]["iteration"] = serde_json::Value::from(2);
            value["loops"][0]["revision"] = serde_json::Value::from(2);
            value["loops"][0]["lastKey"] = serde_json::Value::from("lk2");
            value["loops"][0]["lastOperation"] = serde_json::Value::from("advance");
            value["revision"] = serde_json::Value::from(3);
        });
        assert!(!loop_jump.preserves_history_of(&prior));
        let two_loops = prior.add_loop(2, &scope(), 1, "loop-2", 3).unwrap();
        let both_advanced = tampered(&two_loops, |value| {
            for entry in value["loops"].as_array_mut().unwrap().iter_mut() {
                entry["iteration"] = serde_json::Value::from(1);
                entry["revision"] = serde_json::Value::from(1);
                entry["lastKey"] = serde_json::Value::from("lk1");
                entry["lastOperation"] = serde_json::Value::from("advance");
            }
            value["revision"] = serde_json::Value::from(4);
        });
        assert!(!both_advanced.preserves_history_of(&two_loops));
        let leased = tampered(&waiting(), |value| {
            value["leaseGeneration"] = serde_json::Value::from(99);
            value["revision"] = serde_json::Value::from(1);
        });
        assert!(!leased.preserves_history_of(&waiting()));
        let forged_new =
            tampered(&running(), |value| {
                value["loops"].as_array_mut().unwrap().push(serde_json::json!({
                "version": 1, "loopId": "loop-9", "iteration": 5, "limit": 9,
                "revision": 5, "status": "active", "lastKey": "k9", "lastOperation": "advance"
            }));
                value["revision"] = serde_json::Value::from(6);
            });
        assert!(!forged_new.preserves_history_of(&running()));
        let forged_same_revision = tampered(&prior, |value| {
            value["loops"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({
                    "version": 1, "loopId": "loop-2", "iteration": 0, "limit": 3,
                    "revision": 0, "status": "active", "lastKey": null, "lastOperation": null
                }));
        });
        assert!(!forged_same_revision.preserves_history_of(&prior));
        let mut forged_finished = waiting();
        forged_finished.status = CheckpointStatus::Finished;
        forged_finished.revision = 1;
        forged_finished.lease_generation = 1;
        forged_finished.current_node = None;
        forged_finished.finish_key = Some("fin".to_owned());
        assert!(!forged_finished.preserves_history_of(&waiting()));
        let waiting_lease = waiting()
            .acquire_lease(0, &scope())
            .unwrap()
            .release_lease(1, &scope(), 1)
            .unwrap();
        let mut forged_running = waiting_lease.clone();
        forged_running.status = CheckpointStatus::Running;
        forged_running.revision = 3;
        assert!(!forged_running.preserves_history_of(&waiting_lease));
        let forged_completed = tampered(&running(), |value| {
            value["loops"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({
                    "version": 1, "loopId": "loop-9", "iteration": 0, "limit": 3,
                    "revision": 0, "status": "completed", "lastKey": null, "lastOperation": null
                }));
            value["revision"] = serde_json::Value::from(2);
        });
        assert!(!forged_completed.preserves_history_of(&running()));
        let forged_exhausted = tampered(&running(), |value| {
            value["loops"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({
                    "version": 1, "loopId": "loop-9", "iteration": 0, "limit": 3,
                    "revision": 0, "status": "exhausted", "lastKey": null, "lastOperation": null
                }));
            value["revision"] = serde_json::Value::from(2);
        });
        assert!(!forged_exhausted.preserves_history_of(&running()));
        let legit_finished = waiting()
            .acquire_lease(0, &scope())
            .unwrap()
            .finish(1, &scope(), 1, "fin")
            .unwrap();
        assert!(legit_finished.preserves_history_of(&waiting()));
        let legit_completed = running()
            .add_loop(1, &scope(), 1, "loop-9", 3)
            .unwrap()
            .complete_loop(2, &scope(), 1, "loop-9", "ck1")
            .unwrap();
        assert!(legit_completed.preserves_history_of(&running()));
    }

    #[test]
    fn preserves_history_rejects_current_forgery_without_new_step() {
        let base = running().add_loop(1, &scope(), 1, "loop-1", 3).unwrap();
        let forged_current = tampered(&base, |value| {
            value["currentNode"] = serde_json::Value::from("u");
            value["revision"] = serde_json::Value::from(3);
        });
        assert!(!forged_current.preserves_history_of(&base));
        let legit_finished = waiting()
            .acquire_lease(0, &scope())
            .unwrap()
            .finish(1, &scope(), 1, "fin")
            .unwrap();
        assert!(legit_finished.preserves_history_of(&waiting()));
        let forged_finished = tampered(&legit_finished, |value| {
            value["currentNode"] = serde_json::Value::from("t");
        });
        assert!(!forged_finished.preserves_history_of(&waiting()));
    }

    #[test]
    fn preserves_history_rejects_terminal_revival_and_sessionless_effects() {
        let finished = running().finish(1, &scope(), 1, "fin").unwrap();
        let mut revived = finished.clone();
        revived.status = CheckpointStatus::Waiting;
        revived.finish_key = None;
        revived.current_node = Some("u".to_owned());
        assert!(!revived.preserves_history_of(&finished));
        let mut revived_running = revived.clone();
        revived_running.status = CheckpointStatus::Running;
        revived_running.lease_generation = 2;
        revived_running.revision = 3;
        assert!(!revived_running.preserves_history_of(&finished));
        assert!(finished.preserves_history_of(&finished));

        let mut forged_step = waiting();
        forged_step.steps = vec![receipt("t", "k1", "o1")];
        forged_step.current_node = Some("u".to_owned());
        forged_step.revision = 1;
        assert!(!forged_step.preserves_history_of(&waiting()));
        let legit = waiting()
            .acquire_lease(0, &scope())
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "o1",
                next_node: Some("u"),
            })
            .unwrap()
            .release_lease(2, &scope(), 1)
            .unwrap();
        assert!(legit.preserves_history_of(&waiting()));

        let mut forged_pin = running();
        forged_pin.pin.graph_revision = 8;
        forged_pin.revision = 2;
        assert!(!forged_pin.preserves_history_of(&running()));

        let added = running().add_loop(1, &scope(), 1, "loop-1", 1).unwrap();
        let completed_at_limit = tampered(&added, |value| {
            value["loops"][0]["iteration"] = serde_json::Value::from(1);
            value["loops"][0]["revision"] = serde_json::Value::from(2);
            value["loops"][0]["status"] = serde_json::Value::from("completed");
            value["loops"][0]["lastKey"] = serde_json::Value::from("ck1");
            value["loops"][0]["lastOperation"] = serde_json::Value::from("complete");
            value["revision"] = serde_json::Value::from(4);
        });
        assert!(!completed_at_limit.preserves_history_of(&added));
        let forged_new_completed = tampered(&running(), |value| {
            value["loops"].as_array_mut().unwrap().push(serde_json::json!({
                "version": 1, "loopId": "loop-9", "iteration": 1, "limit": 1,
                "revision": 2, "status": "completed", "lastKey": "ck9",
                "lastOperation": "complete"
            }));
            value["revision"] = serde_json::Value::from(4);
        });
        assert!(!forged_new_completed.preserves_history_of(&running()));
    }

    #[test]
    fn resume_rejects_finished_terminal_checkpoint() {
        let finished = running().finish(1, &scope(), 1, "fin").unwrap();
        assert_eq!(code(finished.resume()), "GRAPH_CHECKPOINT_TERMINATED");
        assert_eq!(
            code(finished.resume_for(&document())),
            "GRAPH_CHECKPOINT_TERMINATED"
        );
        let parsed = CheckpointState::parse(&finished.encode().unwrap()).unwrap();
        assert_eq!(code(parsed.resume()), "GRAPH_CHECKPOINT_TERMINATED");
    }

    #[test]
    fn preserves_history_rejects_cursor_skip_past_pending_node() {
        let prior = running();
        let skipped = prior
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "u",
                key: "k2",
                output: "o2",
                next_node: Some("v"),
            })
            .unwrap();
        assert_eq!(skipped.current_node(), Some("v"));
        assert!(!skipped.preserves_history_of(&prior));
        let settled_skipped = prior
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "u",
                key: "k2",
                output: "o2",
                next_node: None,
            })
            .unwrap();
        assert!(!settled_skipped.preserves_history_of(&prior));
        let legit = prior
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope(),
                lease_generation: 1,
                node_id: "t",
                key: "k1",
                output: "o1",
                next_node: Some("u"),
            })
            .unwrap();
        assert!(legit.preserves_history_of(&prior));
        let finished = prior.finish(1, &scope(), 1, "fin").unwrap();
        assert!(finished.preserves_history_of(&prior));
    }
}
