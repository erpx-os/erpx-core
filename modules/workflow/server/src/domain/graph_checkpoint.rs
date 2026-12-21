use super::graph_document::{GraphDocument, SCHEMA_VERSION as GRAPH_SCHEMA_VERSION};
use super::graph_loop::{LoopOperation, LoopState};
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
        if !valid_id(graph_id) {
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
        valid_id(&self.graph_id) && self.graph_schema_version == GRAPH_SCHEMA_VERSION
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
        state.resume()
    }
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
        let current_ok = self.current_node.as_deref().map_or(true, valid_id)
            && self
                .steps
                .iter()
                .all(|step| self.current_node.as_deref() != Some(step.node_id.as_str()));
        if !coherent
            || !self.scope.validate()
            || !self.pin.validate()
            || !steps_ok
            || !keys_unique
            || stored > MAX_STORED_OUTPUT_BYTES
            || !loops_ok
            || !current_ok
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
            && expected_revision == state.revision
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

    pub fn complete_step(
        &self,
        expected_revision: u64,
        scope: &CheckpointScope,
        lease_generation: u64,
        node_id: &str,
        key: &str,
        output: &str,
        next_node: Option<&str>,
    ) -> Result<Self, BusinessError> {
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
            .complete_step(1, &scope(), 1, "t", "k1", "done", Some("u"))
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
            .complete_step(1, &scope(), 1, "t", "k1", "done", Some("u"))
            .unwrap();
        let replayed = applied
            .complete_step(1, &scope(), 1, "t", "k1", "done", Some("u"))
            .unwrap();
        assert_eq!(replayed, applied);
        assert_eq!(replayed.revision(), 2);
        assert_eq!(replayed.steps().len(), 1);
    }

    #[test]
    fn complete_step_same_node_other_key_or_output_conflicts() {
        let applied = running()
            .complete_step(1, &scope(), 1, "t", "k1", "done", Some("u"))
            .unwrap();
        assert_eq!(
            code(applied.complete_step(2, &scope(), 1, "t", "k2", "done", Some("u"))),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.complete_step(2, &scope(), 1, "t", "k1", "other", Some("u"))),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
        assert_eq!(
            code(applied.complete_step(2, &scope(), 1, "u", "k1", "done", None)),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
    }

    #[test]
    fn complete_step_requires_running_current_lease_and_revision() {
        assert_eq!(
            code(waiting().complete_step(0, &scope(), 0, "t", "k1", "done", None)),
            "GRAPH_CHECKPOINT_NOT_RUNNING"
        );
        assert_eq!(
            code(running().complete_step(1, &scope(), 9, "t", "k1", "done", None)),
            "GRAPH_CHECKPOINT_LEASE_FENCED"
        );
        assert_eq!(
            code(running().complete_step(1, &foreign_scope(), 1, "t", "k1", "done", None)),
            "GRAPH_CHECKPOINT_SCOPE_MISMATCH"
        );
        assert_eq!(
            code(running().complete_step(0, &scope(), 1, "t", "k1", "done", None)),
            "GRAPH_CHECKPOINT_REVISION_CONFLICT"
        );
        assert_eq!(
            code(running().complete_step(1, &scope(), 1, "has space", "k1", "done", None)),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
        assert_eq!(
            code(running().complete_step(1, &scope(), 1, "t", "k1", "done", Some("has space"))),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
    }

    #[test]
    fn complete_step_rejects_next_node_already_completed() {
        let state = running()
            .complete_step(1, &scope(), 1, "t", "k1", "done", Some("u"))
            .unwrap();
        assert_eq!(
            code(state.complete_step(2, &scope(), 1, "u", "k2", "done", Some("t"))),
            "GRAPH_CHECKPOINT_INPUT_INVALID"
        );
    }

    #[test]
    fn finish_is_terminal_and_replays_with_same_key() {
        let applied = running()
            .complete_step(1, &scope(), 1, "t", "k1", "done", None)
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
            code(applied.complete_step(3, &scope(), 1, "u", "k2", "done", None)),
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
            code(reacquired.complete_step(3, &scope(), 1, "t", "k1", "done", None)),
            "GRAPH_CHECKPOINT_LEASE_FENCED"
        );
        assert_eq!(
            code(released.release_lease(2, &scope(), 9)),
            "GRAPH_CHECKPOINT_LEASE_FENCED"
        );
    }

    #[test]
    fn resume_after_restart_keeps_completed_steps_without_replay() {
        let crashed = running()
            .complete_step(1, &scope(), 1, "t", "k1", "done", Some("u"))
            .unwrap();
        let resumed = crashed.resume().unwrap();
        assert_eq!(resumed.status(), CheckpointStatus::Waiting);
        assert_eq!(resumed.revision(), 2);
        assert_eq!(resumed.lease_generation(), 1);
        assert_eq!(resumed.current_node(), Some("u"));
        assert_eq!(resumed.step_output("t"), Some("done"));
        assert_eq!(resumed.resume().unwrap(), resumed);
        let reacquired = resumed.acquire_lease(2, &scope()).unwrap();
        assert_eq!(reacquired.lease_generation(), 2);
        assert_eq!(reacquired.revision(), 3);
        let replayed = reacquired
            .complete_step(0, &scope(), 2, "t", "k1", "done", Some("u"))
            .unwrap();
        assert_eq!(replayed, reacquired);
        assert_eq!(replayed.steps().len(), 1);
        let next = replayed
            .complete_step(3, &scope(), 2, "u", "k2", "done", None)
            .unwrap();
        assert_eq!(next.revision(), 4);
        assert_eq!(next.steps().len(), 2);
        assert_eq!(
            code(reacquired.complete_step(3, &scope(), 1, "u", "k2", "done", None)),
            "GRAPH_CHECKPOINT_LEASE_FENCED"
        );
    }

    #[test]
    fn parse_round_trips_waiting_and_finished_and_normalizes_running() {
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
        let parsed = CheckpointState::parse(&running().encode().unwrap()).unwrap();
        assert_eq!(parsed.status(), CheckpointStatus::Waiting);
        assert_eq!(parsed, running().resume().unwrap());
        assert_eq!(parsed.revision(), 1);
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
            code(running().complete_step(1, &scope(), 1, "t", "k1", &oversized, None)),
            "GRAPH_CHECKPOINT_OUTPUT_INVALID"
        );
        assert_eq!(
            code(running().complete_step(1, &scope(), 1, "t", "k1", "a\0b", None)),
            "GRAPH_CHECKPOINT_OUTPUT_INVALID"
        );
        let exact = "x".repeat(MAX_OUTPUT_CHARS);
        let state = running()
            .complete_step(1, &scope(), 1, "t", "k1", &exact, None)
            .unwrap();
        assert_eq!(state.step_output("t").unwrap().len(), MAX_OUTPUT_CHARS);
    }

    #[test]
    fn stored_output_total_is_capped() {
        let block = "x".repeat(MAX_OUTPUT_CHARS);
        let mut state = running();
        for index in 0..16 {
            state = state
                .complete_step(
                    state.revision(),
                    &scope(),
                    1,
                    &format!("n{index:02}"),
                    &format!("k{index}"),
                    &block,
                    Some("z"),
                )
                .unwrap();
        }
        assert_eq!(state.steps().len(), 16);
        assert_eq!(
            code(state.complete_step(17, &scope(), 1, "n16", "k16", &block, None)),
            "GRAPH_CHECKPOINT_OUTPUT_INVALID"
        );
    }

    #[test]
    fn step_count_is_capped() {
        let mut state = running();
        for index in 0..MAX_STEPS {
            state = state
                .complete_step(
                    state.revision(),
                    &scope(),
                    1,
                    &format!("n{index:03}"),
                    &format!("k{index}"),
                    "",
                    None,
                )
                .unwrap();
        }
        assert_eq!(
            code(state.complete_step(513, &scope(), 1, "z9", "k-last", "", None)),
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
        let parsed = CheckpointState::parse(&stepped.encode().unwrap()).unwrap();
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
            .complete_step(1, &scope(), 1, "t", "k1", "héllo→✓", Some("u"))
            .unwrap();
        let parsed = CheckpointState::parse(&state.encode().unwrap()).unwrap();
        assert_eq!(parsed.status(), CheckpointStatus::Waiting);
        assert_eq!(parsed.step_output("t"), Some("héllo→✓"));
        assert_eq!(parsed.current_node(), Some("u"));
    }
}
