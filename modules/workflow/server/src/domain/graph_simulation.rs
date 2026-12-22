use super::graph_branch::{BranchError, BranchPlan};
use super::graph_condition::{ConditionFieldPolicy, ConditionLimits, ConditionValue};
use super::graph_join::{JoinScope, JoinState, JoinStatus};
use super::graph_loop::LoopState;
use erpx_platform_shared_server::public::BusinessError;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_NODES: usize = 512;
pub const MAX_TOKENS: usize = 64;
pub const MAX_STEPS: u64 = 100_000;
pub const MAX_TRACE_EVENTS: usize = (MAX_STEPS as usize) * 4 + 4;
pub const MAX_ID_CHARS: usize = 128;
pub const MAX_SUBFLOW_DEPTH: usize = 16;
const SIM_TENANT: &str = "sim";
const SIM_RUN: &str = "sim";

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SIMULATION_INVALID",
        "Provide a valid synthetic graph with unique nodes and resolvable targets.",
    )
}

fn unsupported() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_VERSION_UNSUPPORTED",
        "Provide a supported graph schema version.",
    )
}

fn limit_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SIMULATION_LIMIT_INVALID",
        "Provide node, token, breakpoint, and step counts within the simulation limits.",
    )
}

fn budget_exhausted() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SIMULATION_BUDGET_EXHAUSTED",
        "The simulation step budget is exhausted.",
    )
}

fn terminated() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SIMULATION_TERMINATED",
        "The simulation has already finished.",
    )
}

fn pin_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SIMULATION_SUBFLOW_PIN_INVALID",
        "Provide a pinned subflow workflow, nonzero version, and 64-character lowercase hex digest.",
    )
}

fn unknown_action() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SIMULATION_ACTION_UNKNOWN",
        "Provide a known simulated action before executing this task.",
    )
}

fn overflow() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SIMULATION_OVERFLOW",
        "The simulation counters cannot advance further.",
    )
}

fn branch_failed(error: &BranchError) -> BusinessError {
    let message = match error {
        BranchError::Invalid => "Provide a valid branch plan for this simulation.",
        BranchError::GuardDenied { .. } => "A branch guard denied this simulation record.",
        BranchError::Tie { .. } => "Branch guards tie at the winning priority.",
        BranchError::NoMatch => "No branch guard matched this simulation record.",
    };
    BusinessError::invalid(error.code(), message)
}

fn join_failed(error: &BusinessError) -> BusinessError {
    BusinessError::invalid(error.code, "A split branch cannot join this simulation.")
}

fn loop_failed(error: &BusinessError) -> BusinessError {
    BusinessError::invalid(error.code, "A bounded loop cannot advance this simulation.")
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Start,
    End,
    Task,
    Condition,
    Split,
    Join,
    Loop,
    Subflow,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimSubflowPin {
    workflow_id: String,
    version: u32,
    digest: String,
}

impl SimSubflowPin {
    pub fn new(workflow_id: &str, version: u32, digest: &str) -> Result<Self, BusinessError> {
        let pin = Self {
            workflow_id: workflow_id.to_owned(),
            version,
            digest: digest.to_owned(),
        };
        pin.validate()?;
        Ok(pin)
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.workflow_id) || self.version == 0 || !valid_digest(&self.digest) {
            return Err(pin_invalid());
        }
        Ok(())
    }

    fn key(&self) -> (String, u32, String) {
        (self.workflow_id.clone(), self.version, self.digest.clone())
    }

    pub fn workflow_id(&self) -> &str {
        &self.workflow_id
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubflowFixture {
    pin: SimSubflowPin,
    graph: SimGraph,
}

impl SubflowFixture {
    pub fn new(pin: SimSubflowPin, graph: SimGraph) -> Result<Self, BusinessError> {
        pin.validate()?;
        graph.validate()?;
        Ok(Self { pin, graph })
    }

    pub fn pin(&self) -> &SimSubflowPin {
        &self.pin
    }

    pub fn graph(&self) -> &SimGraph {
        &self.graph
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimNode {
    id: String,
    kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    targets: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    join: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    body: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plan: Option<BranchPlan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pin: Option<SimSubflowPin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    action: Option<String>,
}

fn node_id(id: &str) -> Result<String, BusinessError> {
    if valid_id(id) {
        Ok(id.to_owned())
    } else {
        Err(invalid())
    }
}

fn node_ref(value: &str) -> Result<String, BusinessError> {
    node_id(value)
}

impl SimNode {
    fn build(kind: Kind, id: &str) -> Result<Self, BusinessError> {
        Ok(Self {
            id: node_id(id)?,
            kind,
            next: None,
            targets: Vec::new(),
            join: None,
            body: None,
            exit: None,
            limit: None,
            plan: None,
            pin: None,
            action: None,
        })
    }

    pub fn start(id: &str, next: &str) -> Result<Self, BusinessError> {
        let mut node = Self::build(Kind::Start, id)?;
        node.next = Some(node_ref(next)?);
        Ok(node)
    }

    pub fn end(id: &str) -> Result<Self, BusinessError> {
        Self::build(Kind::End, id)
    }

    pub fn task(id: &str, next: &str) -> Result<Self, BusinessError> {
        let mut node = Self::build(Kind::Task, id)?;
        node.next = Some(node_ref(next)?);
        Ok(node)
    }

    pub fn action_task(id: &str, next: &str, action: &str) -> Result<Self, BusinessError> {
        let mut node = Self::build(Kind::Task, id)?;
        node.next = Some(node_ref(next)?);
        node.action = Some(node_id(action)?);
        Ok(node)
    }

    pub fn cond(id: &str, plan: BranchPlan) -> Result<Self, BusinessError> {
        let mut node = Self::build(Kind::Condition, id)?;
        node.plan = Some(plan);
        Ok(node)
    }

    pub fn split(id: &str, targets: &[&str], join: &str) -> Result<Self, BusinessError> {
        if targets.len() < 2 || targets.len() > MAX_TOKENS {
            return Err(limit_invalid());
        }
        let mut owned: Vec<String> = Vec::with_capacity(targets.len());
        for target in targets {
            owned.push(node_ref(target)?);
        }
        owned.sort();
        if owned.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(invalid());
        }
        let mut node = Self::build(Kind::Split, id)?;
        node.targets = owned;
        node.join = Some(node_ref(join)?);
        Ok(node)
    }

    pub fn join(id: &str, next: &str) -> Result<Self, BusinessError> {
        let mut node = Self::build(Kind::Join, id)?;
        node.next = Some(node_ref(next)?);
        Ok(node)
    }

    pub fn loop_node(id: &str, body: &str, exit: &str, limit: u32) -> Result<Self, BusinessError> {
        LoopState::new(id, limit).map_err(|_| limit_invalid())?;
        let mut node = Self::build(Kind::Loop, id)?;
        node.body = Some(node_ref(body)?);
        node.exit = Some(node_ref(exit)?);
        node.limit = Some(limit);
        Ok(node)
    }

    pub fn subflow(id: &str, next: &str, pin: SimSubflowPin) -> Result<Self, BusinessError> {
        pin.validate()?;
        let mut node = Self::build(Kind::Subflow, id)?;
        node.next = Some(node_ref(next)?);
        node.pin = Some(pin);
        Ok(node)
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn next(&self) -> Option<&str> {
        self.next.as_deref()
    }

    pub fn targets(&self) -> &[String] {
        &self.targets
    }

    pub fn join_target(&self) -> Option<&str> {
        self.join.as_deref()
    }

    pub fn body(&self) -> Option<&str> {
        self.body.as_deref()
    }

    pub fn exit(&self) -> Option<&str> {
        self.exit.as_deref()
    }

    pub fn limit(&self) -> Option<u32> {
        self.limit
    }

    pub fn plan(&self) -> Option<&BranchPlan> {
        self.plan.as_ref()
    }

    pub fn pin(&self) -> Option<&SimSubflowPin> {
        self.pin.as_ref()
    }

    pub fn action(&self) -> Option<&str> {
        self.action.as_deref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimGraph {
    version: u32,
    nodes: Vec<SimNode>,
}

impl SimGraph {
    pub fn new(mut nodes: Vec<SimNode>) -> Result<Self, BusinessError> {
        nodes.sort_by(|left, right| left.id.cmp(&right.id));
        let graph = Self {
            version: SCHEMA_VERSION,
            nodes,
        };
        graph.validate()?;
        Ok(graph)
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn nodes(&self) -> &[SimNode] {
        &self.nodes
    }

    pub fn node(&self, id: &str) -> Option<&SimNode> {
        self.nodes
            .binary_search_by(|node| node.id.as_str().cmp(id))
            .ok()
            .map(|index| &self.nodes[index])
    }

    pub fn start(&self) -> Option<&SimNode> {
        self.nodes.iter().find(|node| node.kind == Kind::Start)
    }

    fn refs<'a>(&self, node: &'a SimNode) -> Vec<&'a str> {
        let mut refs: Vec<&str> = Vec::new();
        if let Some(next) = &node.next {
            refs.push(next);
        }
        for target in &node.targets {
            refs.push(target);
        }
        if let Some(join) = &node.join {
            refs.push(join);
        }
        if let Some(body) = &node.body {
            refs.push(body);
        }
        if let Some(exit) = &node.exit {
            refs.push(exit);
        }
        if let Some(plan) = &node.plan {
            for branch in plan.branches() {
                refs.push(branch.target());
            }
        }
        refs
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.version != SCHEMA_VERSION {
            return Err(unsupported());
        }
        if self.nodes.is_empty() {
            return Err(invalid());
        }
        if self.nodes.len() > MAX_NODES {
            return Err(limit_invalid());
        }
        let mut ids: HashSet<&str> = HashSet::new();
        let mut starts = 0usize;
        let mut ends = 0usize;
        let mut joins: HashSet<&str> = HashSet::new();
        for node in &self.nodes {
            if !valid_id(&node.id) || !ids.insert(node.id.as_str()) {
                return Err(invalid());
            }
            match node.kind {
                Kind::Start => {
                    starts += 1;
                    if node.next.is_none() {
                        return Err(invalid());
                    }
                }
                Kind::End => {
                    ends += 1;
                    if node.next.is_some() {
                        return Err(invalid());
                    }
                }
                Kind::Task | Kind::Join => {
                    if node.next.is_none() {
                        return Err(invalid());
                    }
                    if let Some(action) = &node.action {
                        if node.kind != Kind::Task || !valid_id(action) {
                            return Err(invalid());
                        }
                    }
                }
                Kind::Condition => {
                    let plan = node.plan.as_ref().ok_or_else(invalid)?;
                    if plan.branches().len() < 2 {
                        return Err(invalid());
                    }
                }
                Kind::Split => {
                    if node.targets.len() < 2
                        || node.targets.len() > MAX_TOKENS
                        || node.join.is_none()
                    {
                        return Err(limit_invalid());
                    }
                    if node.targets.windows(2).any(|pair| pair[0] == pair[1]) {
                        return Err(invalid());
                    }
                    let join = node.join.as_deref().ok_or_else(invalid)?;
                    let target_node = self.node(join).ok_or_else(invalid)?;
                    if target_node.kind != Kind::Join || !joins.insert(join) {
                        return Err(invalid());
                    }
                }
                Kind::Subflow => {
                    let pin = node.pin.as_ref().ok_or_else(pin_invalid)?;
                    pin.validate()?;
                    if node.next.is_none() {
                        return Err(invalid());
                    }
                }
                Kind::Loop => {
                    let limit = node.limit.ok_or_else(invalid)?;
                    LoopState::new(&node.id, limit).map_err(|_| limit_invalid())?;
                    if node.body.is_none() || node.exit.is_none() || node.body == node.exit {
                        return Err(invalid());
                    }
                }
            }
        }
        if starts != 1 || ends == 0 {
            return Err(invalid());
        }
        for node in &self.nodes {
            for reference in self.refs(node) {
                if reference == node.id.as_str() || self.node(reference).is_none() {
                    return Err(invalid());
                }
            }
            if node.kind == Kind::Split {
                let join = node.join.as_deref().ok_or_else(invalid)?;
                if self.node(join).map(|target| target.kind) != Some(Kind::Join) {
                    return Err(invalid());
                }
            }
            if node.kind == Kind::Condition
                && let Some(plan) = &node.plan
            {
                for branch in plan.branches() {
                    if self.node(branch.target()).is_none() {
                        return Err(invalid());
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TraceEvent {
    Executed {
        node: String,
    },
    BranchChosen {
        node: String,
        branch: String,
        target: String,
        fallback: bool,
    },
    SplitCreated {
        node: String,
        branches: Vec<String>,
    },
    JoinPending {
        node: String,
        remaining: usize,
    },
    Joined {
        node: String,
    },
    LoopBody {
        node: String,
        iteration: u32,
    },
    LoopExit {
        node: String,
    },
    BreakpointHit {
        node: String,
    },
    SubflowPaused {
        node: String,
        workflow_id: String,
        version: u32,
        digest: String,
    },
    SubflowCompleted {
        node: String,
        workflow_id: String,
        version: u32,
        digest: String,
        steps: u64,
    },
    Finished {
        node: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Running,
    Paused,
    Finished,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepOutcome {
    node: String,
    status: Status,
    breakpoint: bool,
}

impl StepOutcome {
    pub fn node(&self) -> &str {
        &self.node
    }

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn is_breakpoint(&self) -> bool {
        self.breakpoint
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Token {
    id: u64,
    node: String,
    stack: Vec<(String, u32, String)>,
}

impl Token {
    fn new(id: u64, node: String) -> Self {
        Self {
            id,
            node,
            stack: Vec::new(),
        }
    }
}

type Scope = (String, u32, String);

pub struct Simulator {
    graph: SimGraph,
    record: Vec<(String, ConditionValue)>,
    policy: ConditionFieldPolicy,
    limits: ConditionLimits,
    tokens: Vec<Token>,
    joins: BTreeMap<(String, u32), JoinState>,
    loops: BTreeMap<String, LoopState>,
    trace: Vec<TraceEvent>,
    steps: u64,
    max_steps: u64,
    next_token: u64,
    breakpoints: BTreeSet<String>,
    paused: Option<(u64, String)>,
    skip_breakpoint: Option<(u64, String)>,
    fixtures: BTreeMap<(String, u32, String), SubflowFixture>,
    subflow_waiting: Option<(u64, String)>,
    subflow_depth: usize,
    finished: bool,
    last_node: Option<String>,
    known_actions: BTreeSet<String>,
    scope: Scope,
    scoped: BTreeSet<(Scope, String)>,
    bp_node: Option<String>,
    saved: BTreeMap<(u64, String, String, u32, String), Box<Simulator>>,
}

impl Simulator {
    pub fn new(
        graph: SimGraph,
        record: Vec<(String, ConditionValue)>,
        policy: ConditionFieldPolicy,
        limits: ConditionLimits,
        max_steps: u64,
    ) -> Result<Self, BusinessError> {
        graph.validate()?;
        if max_steps == 0 || max_steps > MAX_STEPS {
            return Err(limit_invalid());
        }
        if record.len() > limits.max_record_fields {
            return Err(limit_invalid());
        }
        let start = graph.start().ok_or_else(invalid)?.id().to_owned();
        let mut sim = Self {
            graph,
            record,
            policy,
            limits,
            tokens: Vec::new(),
            joins: BTreeMap::new(),
            loops: BTreeMap::new(),
            trace: Vec::new(),
            steps: 0,
            max_steps,
            next_token: 2,
            breakpoints: BTreeSet::new(),
            paused: None,
            skip_breakpoint: None,
            fixtures: BTreeMap::new(),
            subflow_waiting: None,
            subflow_depth: 0,
            finished: false,
            last_node: None,
            known_actions: BTreeSet::new(),
            scope: (String::new(), 0, String::new()),
            scoped: BTreeSet::new(),
            bp_node: None,
            saved: BTreeMap::new(),
        };
        sim.tokens.push(Token::new(1, start));
        Ok(sim)
    }

    pub fn graph(&self) -> &SimGraph {
        &self.graph
    }

    pub fn record(&self) -> &[(String, ConditionValue)] {
        &self.record
    }

    pub fn status(&self) -> Status {
        if self.finished {
            Status::Finished
        } else if self.paused.is_some() || self.subflow_waiting.is_some() {
            Status::Paused
        } else {
            Status::Running
        }
    }

    pub fn steps(&self) -> u64 {
        self.steps
    }

    pub fn max_steps(&self) -> u64 {
        self.max_steps
    }

    pub fn trace(&self) -> &[TraceEvent] {
        &self.trace
    }

    pub fn pending(&self) -> Vec<String> {
        self.tokens.iter().map(|token| token.node.clone()).collect()
    }

    pub fn token_count(&self) -> usize {
        self.tokens.len()
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn is_paused(&self) -> bool {
        self.paused.is_some() || self.subflow_waiting.is_some()
    }

    pub fn last_node(&self) -> Option<&str> {
        self.last_node.as_deref()
    }

    pub fn paused_node(&self) -> Option<&str> {
        if let Some((_, node)) = &self.paused {
            return Some(node.as_str());
        }
        self.subflow_waiting.as_ref().map(|(_, node)| node.as_str())
    }

    pub fn subflow_waiting_node(&self) -> Option<&str> {
        self.subflow_waiting.as_ref().map(|(_, node)| node.as_str())
    }

    pub fn register_action(&mut self, action: &str) -> Result<(), BusinessError> {
        if !valid_id(action) {
            return Err(invalid());
        }
        self.known_actions.insert(action.to_owned());
        Ok(())
    }

    pub fn knows_action(&self, action: &str) -> bool {
        self.known_actions.contains(action)
    }

    pub fn add_subflow_fixture(&mut self, fixture: SubflowFixture) -> Result<(), BusinessError> {
        fixture.pin.validate()?;
        fixture.graph.validate()?;
        let key = fixture.pin.key();
        if self.fixtures.contains_key(&key) {
            return Err(invalid());
        }
        self.fixtures.insert(key, fixture);
        Ok(())
    }

    pub fn breakpoints(&self) -> &BTreeSet<String> {
        &self.breakpoints
    }

    pub fn set_breakpoint(&mut self, node: &str) -> Result<(), BusinessError> {
        if !valid_id(node) {
            return Err(invalid());
        }
        let mut scopes: Vec<Scope> = Vec::new();
        if self.graph.node(node).is_some() {
            scopes.push(self.scope.clone());
        } else {
            for fixture in self.fixtures.values() {
                if fixture.graph.node(node).is_some() {
                    scopes.push(fixture.pin.key());
                }
            }
        }
        if scopes.is_empty() {
            return Err(invalid());
        }
        if self.breakpoints.len() >= MAX_NODES && !self.breakpoints.contains(node) {
            return Err(limit_invalid());
        }
        self.breakpoints.insert(node.to_owned());
        for scope in scopes {
            self.scoped.insert((scope, node.to_owned()));
        }
        Ok(())
    }

    pub fn clear_breakpoint(&mut self, node: &str) -> bool {
        self.scoped.retain(|(_, id)| id.as_str() != node);
        self.breakpoints.remove(node)
    }

    pub fn clear_breakpoints(&mut self) {
        self.scoped.clear();
        self.breakpoints.clear();
    }

    pub fn resume(&mut self) {
        if let Some(paused) = self.paused.take() {
            self.skip_breakpoint = Some(paused);
        }
        self.bp_node = None;
        self.subflow_waiting = None;
    }

    fn outcome(&self, node: &str, breakpoint: bool) -> StepOutcome {
        StepOutcome {
            node: node.to_owned(),
            status: self.status(),
            breakpoint,
        }
    }

    fn rotate_front(&mut self) {
        if self.tokens.len() > 1 {
            let token = self.tokens.remove(0);
            self.tokens.push(token);
        }
    }

    fn bump(&mut self) -> Result<(), BusinessError> {
        if self.steps >= self.max_steps {
            return Err(budget_exhausted());
        }
        self.steps = self.steps.checked_add(1).ok_or_else(overflow)?;
        Ok(())
    }

    fn peek_id(&self) -> Result<(u64, u64), BusinessError> {
        Ok((
            self.next_token,
            self.next_token.checked_add(1).ok_or_else(overflow)?,
        ))
    }

    fn peek_ids(&self, count: usize) -> Result<u64, BusinessError> {
        let count = u64::try_from(count).map_err(|_| limit_invalid())?;
        self.next_token.checked_add(count).ok_or_else(overflow)
    }

    pub fn step(&mut self) -> Result<StepOutcome, BusinessError> {
        if self.finished {
            return Err(terminated());
        }
        if let Some((_, node)) = &self.paused {
            return Ok(self.outcome(node, true));
        }
        if let Some((_, node)) = &self.subflow_waiting {
            return Ok(self.outcome(node, self.bp_node.is_some()));
        }
        if self.trace.len() + 2 > MAX_TRACE_EVENTS {
            return Err(limit_invalid());
        }
        let token = self.tokens.first().cloned().ok_or_else(invalid)?;
        let node = self.graph.node(&token.node).cloned().ok_or_else(invalid)?;
        let skip = self.skip_breakpoint.clone();
        let skipping = matches!(&skip, Some((id, node)) if *id == token.id && *node == token.node);
        if matches!(&skip, Some((id, node)) if *id == token.id && *node != token.node) {
            self.skip_breakpoint = None;
        }
        let at_bp = self
            .scoped
            .contains(&(self.scope.clone(), token.node.clone()));
        if at_bp && !skipping {
            self.paused = Some((token.id, token.node.clone()));
            self.bp_node = Some(token.node.clone());
            self.trace.push(TraceEvent::BreakpointHit {
                node: token.node.clone(),
            });
            self.last_node = Some(token.node.clone());
            return Ok(self.outcome(&token.node, true));
        }
        match node.kind {
            Kind::Start | Kind::Task => {
                if node.kind == Kind::Task
                    && let Some(action) = &node.action
                    && !self.known_actions.contains(action)
                {
                    return Err(unknown_action());
                }
                let next = node.next.clone().ok_or_else(invalid)?;
                self.bump()?;
                self.tokens[0].node = next;
                self.rotate_front();
                self.trace.push(TraceEvent::Executed {
                    node: node.id.clone(),
                });
                self.last_node = Some(node.id.clone());
                Ok(self.outcome(&node.id, false))
            }
            Kind::End => {
                self.bump()?;
                self.tokens.remove(0);
                self.trace.push(TraceEvent::Executed {
                    node: node.id.clone(),
                });
                self.last_node = Some(node.id.clone());
                if self.tokens.is_empty() {
                    self.finished = true;
                    self.trace.push(TraceEvent::Finished {
                        node: node.id.clone(),
                    });
                }
                Ok(self.outcome(&node.id, false))
            }
            Kind::Condition => {
                let plan = node.plan.clone().ok_or_else(invalid)?;
                let choice = plan
                    .select(&self.record, &self.policy, &self.limits)
                    .map_err(|error| branch_failed(&error))?;
                self.bump()?;
                self.tokens[0].node = choice.target().to_owned();
                self.rotate_front();
                self.trace.push(TraceEvent::Executed {
                    node: node.id.clone(),
                });
                self.trace.push(TraceEvent::BranchChosen {
                    node: node.id.clone(),
                    branch: choice.branch().to_owned(),
                    target: choice.target().to_owned(),
                    fallback: choice.is_fallback(),
                });
                self.last_node = Some(node.id.clone());
                Ok(self.outcome(&node.id, false))
            }
            Kind::Split => self.step_split(&token, &node),
            Kind::Join => self.step_join(&token, &node),
            Kind::Loop => self.step_loop(&token, &node),
            Kind::Subflow => self.step_subflow(&token, &node),
        }
    }

    fn step_split(&mut self, token: &Token, node: &SimNode) -> Result<StepOutcome, BusinessError> {
        let join_id = node.join.clone().ok_or_else(invalid)?;
        let targets = node.targets.clone();
        if targets.len() < 2 || targets.len() > MAX_TOKENS {
            return Err(limit_invalid());
        }
        if self.tokens.len() - 1 + targets.len() > MAX_TOKENS {
            return Err(limit_invalid());
        }
        let after = self.peek_ids(targets.len())?;
        let activation = u32::try_from(self.joins.keys().filter(|(id, _)| *id == join_id).count())
            .map_err(|_| overflow())?;
        let scope = JoinScope::new(SIM_TENANT, SIM_RUN, &join_id, activation)
            .map_err(|error| join_failed(&error))?;
        let refs: Vec<&str> = targets.iter().map(String::as_str).collect();
        let state = JoinState::fork(scope, &refs).map_err(|error| join_failed(&error))?;
        self.bump()?;
        self.tokens.remove(0);
        self.joins.insert((join_id.clone(), activation), state);
        for target in &targets {
            let id = self.next_token;
            self.next_token += 1;
            let mut stack = token.stack.clone();
            stack.push((join_id.clone(), activation, target.clone()));
            self.tokens.push(Token {
                id,
                node: target.clone(),
                stack,
            });
        }
        self.next_token = after;
        self.trace.push(TraceEvent::Executed {
            node: node.id.clone(),
        });
        self.trace.push(TraceEvent::SplitCreated {
            node: node.id.clone(),
            branches: targets,
        });
        self.last_node = Some(node.id.clone());
        Ok(self.outcome(&node.id, false))
    }

    fn step_join(&mut self, token: &Token, node: &SimNode) -> Result<StepOutcome, BusinessError> {
        let (join_id, activation, branch) = token.stack.last().cloned().ok_or_else(invalid)?;
        if join_id != node.id {
            return Err(invalid());
        }
        let context = (join_id, activation);
        let state = self.joins.get(&context).cloned().ok_or_else(invalid)?;
        let scope = state.scope().clone();
        let key = format!("tok-{}", token.id);
        let received = state
            .receive(state.revision(), &scope, &branch, &key)
            .map_err(|error| join_failed(&error))?;
        let joined = received.status() == JoinStatus::Joined;
        let remaining = received.remaining();
        let (next_id, after) = if joined {
            self.peek_id()?
        } else {
            (0, self.next_token)
        };
        let next = node.next.clone().ok_or_else(invalid)?;
        self.bump()?;
        self.joins.insert(context, received);
        self.tokens.remove(0);
        self.trace.push(TraceEvent::Executed {
            node: node.id.clone(),
        });
        if joined {
            self.next_token = after;
            let mut stack = token.stack.clone();
            stack.pop();
            self.tokens.push(Token {
                id: next_id,
                node: next,
                stack,
            });
            self.trace.push(TraceEvent::Joined {
                node: node.id.clone(),
            });
        } else {
            self.trace.push(TraceEvent::JoinPending {
                node: node.id.clone(),
                remaining,
            });
        }
        self.last_node = Some(node.id.clone());
        Ok(self.outcome(&node.id, false))
    }

    fn step_loop(&mut self, _token: &Token, node: &SimNode) -> Result<StepOutcome, BusinessError> {
        let limit = node.limit.ok_or_else(invalid)?;
        let body = node.body.clone().ok_or_else(invalid)?;
        let exit = node.exit.clone().ok_or_else(invalid)?;
        let current = match self.loops.get(&node.id) {
            Some(state) => state.clone(),
            None => LoopState::new(&node.id, limit).map_err(|error| loop_failed(&error))?,
        };
        if current.iteration() >= limit {
            self.bump()?;
            self.loops.remove(&node.id);
            self.tokens[0].node = exit;
            self.rotate_front();
            self.trace.push(TraceEvent::Executed {
                node: node.id.clone(),
            });
            self.trace.push(TraceEvent::LoopExit {
                node: node.id.clone(),
            });
            self.last_node = Some(node.id.clone());
            return Ok(self.outcome(&node.id, false));
        }
        let key = format!("{}-{}", node.id, current.iteration() + 1);
        let advanced = current
            .advance(current.revision(), &key)
            .map_err(|error| loop_failed(&error))?;
        let iteration = advanced.iteration();
        self.bump()?;
        self.loops.insert(node.id.clone(), advanced);
        self.tokens[0].node = body;
        self.rotate_front();
        self.trace.push(TraceEvent::Executed {
            node: node.id.clone(),
        });
        self.trace.push(TraceEvent::LoopBody {
            node: node.id.clone(),
            iteration,
        });
        self.last_node = Some(node.id.clone());
        Ok(self.outcome(&node.id, false))
    }

    fn pause_subflow(&mut self, token_id: u64, node_id: &str, pin: &SimSubflowPin) {
        self.subflow_waiting = Some((token_id, node_id.to_owned()));
        let dup = match self.trace.last() {
            Some(TraceEvent::SubflowPaused {
                node,
                workflow_id,
                version,
                digest,
            }) => {
                node.as_str() == node_id
                    && workflow_id.as_str() == pin.workflow_id.as_str()
                    && *version == pin.version
                    && digest.as_str() == pin.digest.as_str()
            }
            _ => false,
        };
        if !dup {
            self.trace.push(TraceEvent::SubflowPaused {
                node: node_id.to_owned(),
                workflow_id: pin.workflow_id.clone(),
                version: pin.version,
                digest: pin.digest.clone(),
            });
        }
        self.last_node = Some(node_id.to_owned());
    }

    fn step_subflow(
        &mut self,
        token: &Token,
        node: &SimNode,
    ) -> Result<StepOutcome, BusinessError> {
        let next = node.next.clone().ok_or_else(invalid)?;
        let pin = node.pin.clone().ok_or_else(pin_invalid)?;
        pin.validate()?;
        if self.subflow_depth >= MAX_SUBFLOW_DEPTH {
            return Err(limit_invalid());
        }
        let Some(fixture) = self.fixtures.get(&pin.key()).cloned() else {
            self.bp_node = None;
            self.pause_subflow(token.id, &node.id, &pin);
            return Ok(self.outcome(&node.id, false));
        };
        let remaining = self
            .max_steps
            .checked_sub(self.steps)
            .ok_or_else(overflow)?;
        if remaining <= 1 {
            return Err(budget_exhausted());
        }
        let child_budget = remaining - 1;
        let key = (
            token.id,
            node.id.clone(),
            pin.workflow_id.clone(),
            pin.version,
            pin.digest.clone(),
        );
        let (mut child, base, restored) = match self.saved.remove(&key) {
            Some(saved) => {
                let mut child = *saved;
                child.resume();
                let base = child.steps();
                (child, base, true)
            }
            None => {
                let mut child = Simulator::new(
                    fixture.graph.clone(),
                    self.record.clone(),
                    self.policy.clone(),
                    self.limits,
                    child_budget,
                )?;
                child.subflow_depth = self.subflow_depth + 1;
                (child, 0, false)
            }
        };
        child.scope = pin.key();
        child.known_actions.clone_from(&self.known_actions);
        for entry in self.fixtures.values().cloned().collect::<Vec<_>>() {
            child.fixtures.entry(entry.pin.key()).or_insert(entry);
        }
        let mut scopes: BTreeSet<Scope> = child.fixtures.keys().cloned().collect();
        scopes.insert(child.scope.clone());
        child.scoped = self
            .scoped
            .iter()
            .filter(|(scope, _)| scopes.contains(scope))
            .cloned()
            .collect();
        child.breakpoints =
            child.scoped.iter().map(|(_, node)| node.clone()).collect();
        child.max_steps = base.checked_add(child_budget).ok_or_else(overflow)?;
        let status = match child.run(child_budget) {
            Ok(status) => status,
            Err(error) => {
                let delta = child.steps().checked_sub(base).ok_or_else(overflow)?;
                self.steps = self.steps.checked_add(delta).ok_or_else(overflow)?;
                if restored {
                    self.saved.insert(key, Box::new(child));
                }
                return Err(error);
            }
        };
        let delta = child.steps().checked_sub(base).ok_or_else(overflow)?;
        if status != Status::Finished {
            let total = self.steps.checked_add(delta).ok_or_else(overflow)?;
            if total > self.max_steps {
                if restored {
                    self.saved.insert(key, Box::new(child));
                }
                return Err(budget_exhausted());
            }
            self.steps = total;
            if let Some(child_node) = child.bp_node.clone() {
                self.bp_node = Some(child_node.clone());
                self.subflow_waiting = Some((token.id, node.id.clone()));
                self.trace.push(TraceEvent::BreakpointHit { node: child_node });
                self.last_node = Some(node.id.clone());
                self.saved.insert(key, Box::new(child));
                return Ok(self.outcome(&node.id, true));
            }
            self.bp_node = None;
            if restored {
                self.saved.insert(key, Box::new(child));
            }
            self.pause_subflow(token.id, &node.id, &pin);
            return Ok(self.outcome(&node.id, false));
        }
        let advance = delta.checked_add(1).ok_or_else(overflow)?;
        let total = self.steps.checked_add(advance).ok_or_else(overflow)?;
        if total > self.max_steps {
            return Err(budget_exhausted());
        }
        self.steps = total;
        self.bp_node = None;
        self.tokens[0].node = next;
        self.rotate_front();
        self.trace.push(TraceEvent::Executed {
            node: node.id.clone(),
        });
        self.trace.push(TraceEvent::SubflowCompleted {
            node: node.id.clone(),
            workflow_id: pin.workflow_id.clone(),
            version: pin.version,
            digest: pin.digest.clone(),
            steps: child.steps(),
        });
        self.last_node = Some(node.id.clone());
        Ok(self.outcome(&node.id, false))
    }

    pub fn run(&mut self, max_steps: u64) -> Result<Status, BusinessError> {
        if max_steps == 0 || max_steps > MAX_STEPS {
            return Err(limit_invalid());
        }
        let mut done = 0u64;
        while done < max_steps {
            if self.status() != Status::Running {
                break;
            }
            let before = self.steps;
            let outcome = self.step()?;
            if outcome.is_breakpoint() {
                break;
            }
            done = done.saturating_add(self.steps.saturating_sub(before));
        }
        Ok(self.status())
    }
}

#[cfg(test)]
mod tests {
    use super::super::graph_branch::Branch;
    use super::super::graph_condition::{ComparisonOperator, ConditionValue, GraphCondition};
    use super::*;

    fn policy() -> ConditionFieldPolicy {
        ConditionFieldPolicy::new(&["amt"])
    }

    fn record(amount: i64) -> Vec<(String, ConditionValue)> {
        vec![("amt".to_string(), ConditionValue::Integer(amount))]
    }

    fn guard(field: &str, value: i64) -> GraphCondition {
        GraphCondition::Comparison {
            field: field.to_string(),
            operator: ComparisonOperator::GreaterThanOrEqual,
            value: ConditionValue::Integer(value),
        }
    }

    fn plan() -> BranchPlan {
        BranchPlan::new(vec![
            Branch::guarded("b-high", "a", 10, guard("amt", 40)).unwrap(),
            Branch::fallback("b-fb", "b", 0).unwrap(),
        ])
        .unwrap()
    }

    fn branch_graph() -> SimGraph {
        SimGraph::new(vec![
            SimNode::start("s", "c").unwrap(),
            SimNode::cond("c", plan()).unwrap(),
            SimNode::task("a", "e").unwrap(),
            SimNode::task("b", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap()
    }

    fn sim(graph: SimGraph, amount: i64, budget: u64) -> Simulator {
        Simulator::new(
            graph,
            record(amount),
            policy(),
            ConditionLimits::default(),
            budget,
        )
        .unwrap()
    }

    fn chosen(sim: &Simulator) -> Vec<(String, String, bool)> {
        sim.trace()
            .iter()
            .filter_map(|event| match event {
                TraceEvent::BranchChosen {
                    branch,
                    target,
                    fallback,
                    ..
                } => Some((branch.clone(), target.clone(), *fallback)),
                _ => None,
            })
            .collect()
    }

    fn code<T>(result: Result<T, BusinessError>) -> &'static str {
        match result {
            Ok(_) => panic!("expected Err"),
            Err(error) => error.code,
        }
    }

    #[test]
    fn matching_guard_takes_named_branch() {
        let mut sim = sim(branch_graph(), 42, 100);
        assert_eq!(sim.run(100).unwrap(), Status::Finished);
        assert_eq!(
            chosen(&sim),
            vec![("b-high".to_string(), "a".to_string(), false)]
        );
        assert!(sim.pending().is_empty());
        assert_eq!(sim.last_node(), Some("e"));
    }

    #[test]
    fn no_match_takes_fallback_branch() {
        let mut sim = sim(branch_graph(), 1, 100);
        assert_eq!(sim.run(100).unwrap(), Status::Finished);
        assert_eq!(
            chosen(&sim),
            vec![("b-fb".to_string(), "b".to_string(), true)]
        );
    }

    #[test]
    fn tie_error_leaves_state_unchanged() {
        let tied = BranchPlan::new(vec![
            Branch::guarded("b-b", "b", 10, guard("amt", 40)).unwrap(),
            Branch::guarded("b-a", "a", 10, guard("amt", 40)).unwrap(),
            Branch::fallback("b-fb", "d", 0).unwrap(),
        ])
        .unwrap();
        let graph = SimGraph::new(vec![
            SimNode::start("s", "c").unwrap(),
            SimNode::cond("c", tied).unwrap(),
            SimNode::task("a", "e").unwrap(),
            SimNode::task("b", "e").unwrap(),
            SimNode::task("d", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph, 42, 100);
        sim.step().unwrap();
        assert_eq!(code(sim.step()), "GRAPH_BRANCH_TIE");
        assert_eq!(sim.steps(), 1);
        assert_eq!(sim.pending(), ["c"]);
        assert_eq!(sim.trace().len(), 1);
        assert_eq!(code(sim.step()), "GRAPH_BRANCH_TIE");
        assert_eq!(sim.steps(), 1);
    }

    #[test]
    fn denied_guard_fails_closed_without_advancing() {
        let denied = BranchPlan::new(vec![
            Branch::guarded("b-high", "a", 10, guard("secret", 1)).unwrap(),
            Branch::fallback("b-fb", "b", 0).unwrap(),
        ])
        .unwrap();
        let graph = SimGraph::new(vec![
            SimNode::start("s", "c").unwrap(),
            SimNode::cond("c", denied).unwrap(),
            SimNode::task("a", "e").unwrap(),
            SimNode::task("b", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph, 42, 100);
        sim.step().unwrap();
        assert_eq!(code(sim.step()), "GRAPH_BRANCH_GUARD_DENIED");
        assert_eq!(sim.steps(), 1);
        assert_eq!(sim.pending(), ["c"]);
    }

    fn split_graph() -> SimGraph {
        SimGraph::new(vec![
            SimNode::start("s", "sp").unwrap(),
            SimNode::split("sp", &["b", "a"], "j").unwrap(),
            SimNode::task("a", "j").unwrap(),
            SimNode::task("b", "j").unwrap(),
            SimNode::join("j", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap()
    }

    fn nested_graph() -> SimGraph {
        SimGraph::new(vec![
            SimNode::start("s", "sp").unwrap(),
            SimNode::split("sp", &["sp2", "b"], "j").unwrap(),
            SimNode::task("b", "j").unwrap(),
            SimNode::split("sp2", &["a2", "a1"], "j2").unwrap(),
            SimNode::task("a1", "j2").unwrap(),
            SimNode::task("a2", "j2").unwrap(),
            SimNode::join("j2", "j").unwrap(),
            SimNode::join("j", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap()
    }

    fn loop_graph(limit: u32) -> SimGraph {
        SimGraph::new(vec![
            SimNode::start("s", "l").unwrap(),
            SimNode::loop_node("l", "t", "e", limit).unwrap(),
            SimNode::task("t", "l").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap()
    }

    fn events(sim: &Simulator, label: &str) -> usize {
        sim.trace()
            .iter()
            .filter(|event| match event {
                TraceEvent::Joined { .. } => label == "joined",
                TraceEvent::JoinPending { .. } => label == "pending",
                TraceEvent::SplitCreated { .. } => label == "split",
                TraceEvent::LoopExit { .. } => label == "exit",
                TraceEvent::BreakpointHit { .. } => label == "breakpoint",
                TraceEvent::Finished { .. } => label == "finished",
                _ => false,
            })
            .count()
    }

    #[test]
    fn split_waits_at_join_until_all_branches_arrive() {
        let mut sim = sim(split_graph(), 0, 100);
        assert_eq!(sim.run(2).unwrap(), Status::Running);
        assert_eq!(sim.token_count(), 2);
        assert_eq!(sim.pending(), ["a", "b"]);
        assert_eq!(sim.run(2).unwrap(), Status::Running);
        assert_eq!(sim.pending(), ["j", "j"]);
        let outcome = sim.step().unwrap();
        assert_eq!(outcome.node(), "j");
        assert_eq!(events(&sim, "joined"), 0);
        assert_eq!(events(&sim, "pending"), 1);
        assert_eq!(sim.run(10).unwrap(), Status::Finished);
        assert_eq!(events(&sim, "split"), 1);
        assert_eq!(events(&sim, "joined"), 1);
        assert_eq!(events(&sim, "finished"), 1);
        assert_eq!(sim.steps(), 7);
    }

    #[test]
    fn nested_split_branch_delivers_to_outer_join() {
        let mut sim = sim(nested_graph(), 0, 100);
        assert_eq!(sim.run(100).unwrap(), Status::Finished);
        assert_eq!(events(&sim, "split"), 2);
        assert_eq!(events(&sim, "joined"), 2);
        assert_eq!(events(&sim, "finished"), 1);
        assert_eq!(sim.steps(), 11);
        assert!(sim.pending().is_empty());
    }

    #[test]
    fn nested_subflow_budget_exhaustion_leaves_state_unchanged() {
        let mut sim = sim(nested_graph(), 0, 5);
        assert_eq!(code(sim.run(100)), "GRAPH_SIMULATION_BUDGET_EXHAUSTED");
        assert_eq!(sim.steps(), 5);
        assert_eq!(sim.pending(), ["a1", "a2"]);
        assert_eq!(sim.trace().len(), 8);
        assert_eq!(events(&sim, "joined"), 0);
        assert_eq!(events(&sim, "pending"), 1);
        assert_eq!(code(sim.step()), "GRAPH_SIMULATION_BUDGET_EXHAUSTED");
        assert_eq!(sim.steps(), 5);
        assert_eq!(sim.pending(), ["a1", "a2"]);
        assert_eq!(sim.trace().len(), 8);
    }

    #[test]
    fn exhausted_budget_in_nested_branch_never_marks_partial_trace_finished() {
        let graph = SimGraph::new(vec![
            SimNode::start("s", "sp").unwrap(),
            SimNode::split("sp", &["sp2", "b"], "j").unwrap(),
            SimNode::task("b", "e").unwrap(),
            SimNode::split("sp2", &["a2", "a1"], "j2").unwrap(),
            SimNode::task("a1", "e").unwrap(),
            SimNode::task("a2", "e").unwrap(),
            SimNode::join("j2", "j").unwrap(),
            SimNode::join("j", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let mut partial = sim(graph.clone(), 0, 5);
        assert_eq!(code(partial.run(100)), "GRAPH_SIMULATION_BUDGET_EXHAUSTED");
        assert_eq!(partial.steps(), 5);
        assert_eq!(partial.status(), Status::Running);
        assert!(!partial.is_finished());
        assert_eq!(partial.pending(), ["a1", "a2"]);
        assert_eq!(partial.trace().len(), 7);
        assert_eq!(events(&partial, "finished"), 0);
        assert_eq!(code(partial.step()), "GRAPH_SIMULATION_BUDGET_EXHAUSTED");
        assert_eq!(partial.steps(), 5);
        assert_eq!(partial.trace().len(), 7);
        assert_eq!(events(&partial, "finished"), 0);
        let mut last_step = sim(graph.clone(), 0, 8);
        assert_eq!(
            code(last_step.run(100)),
            "GRAPH_SIMULATION_BUDGET_EXHAUSTED"
        );
        assert_eq!(last_step.steps(), 8);
        assert_eq!(last_step.pending(), ["e"]);
        assert_eq!(last_step.trace().len(), 10);
        assert_eq!(events(&last_step, "finished"), 0);
        assert_eq!(last_step.status(), Status::Running);
        let mut complete = sim(graph, 0, 100);
        assert_eq!(complete.run(100).unwrap(), Status::Finished);
        assert_eq!(complete.steps(), 9);
        assert_eq!(complete.trace().len(), 12);
        assert_eq!(events(&complete, "finished"), 1);
        assert!(complete.pending().is_empty());
    }

    #[test]
    fn task_cycle_cannot_bypass_step_budget() {
        let graph = SimGraph::new(vec![
            SimNode::start("s", "a").unwrap(),
            SimNode::task("a", "b").unwrap(),
            SimNode::task("b", "a").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph, 0, 4);
        assert_eq!(code(sim.run(100)), "GRAPH_SIMULATION_BUDGET_EXHAUSTED");
        assert_eq!(sim.steps(), 4);
        assert_eq!(sim.pending(), ["b"]);
        assert_eq!(sim.trace().len(), 4);
        assert_eq!(code(sim.run(100)), "GRAPH_SIMULATION_BUDGET_EXHAUSTED");
        assert_eq!(code(sim.step()), "GRAPH_SIMULATION_BUDGET_EXHAUSTED");
        assert_eq!(sim.steps(), 4);
        assert_eq!(sim.pending(), ["b"]);
        assert_eq!(sim.trace().len(), 4);
    }

    #[test]
    fn bounded_loop_runs_body_exactly_limit_times() {
        let mut sim = sim(loop_graph(3), 0, 100);
        assert_eq!(sim.run(100).unwrap(), Status::Finished);
        let iterations: Vec<u32> = sim
            .trace()
            .iter()
            .filter_map(|event| match event {
                TraceEvent::LoopBody { iteration, .. } => Some(*iteration),
                _ => None,
            })
            .collect();
        assert_eq!(iterations, [1, 2, 3]);
        assert_eq!(events(&sim, "exit"), 1);
        assert_eq!(sim.steps(), 9);
    }

    #[test]
    fn breakpoint_pauses_before_node_and_resume_executes_it() {
        let graph = SimGraph::new(vec![
            SimNode::start("s", "t").unwrap(),
            SimNode::task("t", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph, 0, 100);
        sim.set_breakpoint("t").unwrap();
        sim.step().unwrap();
        let hit = sim.step().unwrap();
        assert!(hit.is_breakpoint());
        assert_eq!(hit.node(), "t");
        assert_eq!(hit.status(), Status::Paused);
        assert_eq!(sim.steps(), 1);
        assert_eq!(sim.pending(), ["t"]);
        let again = sim.step().unwrap();
        assert!(again.is_breakpoint());
        assert_eq!(sim.steps(), 1);
        assert_eq!(events(&sim, "breakpoint"), 1);
        sim.resume();
        assert_eq!(sim.run(10).unwrap(), Status::Finished);
        assert_eq!(events(&sim, "breakpoint"), 1);
    }

    #[test]
    fn cleared_breakpoint_never_pauses() {
        let graph = SimGraph::new(vec![
            SimNode::start("s", "t").unwrap(),
            SimNode::task("t", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph, 0, 100);
        sim.set_breakpoint("t").unwrap();
        assert!(sim.clear_breakpoint("t"));
        assert_eq!(sim.run(10).unwrap(), Status::Finished);
        assert_eq!(events(&sim, "breakpoint"), 0);
    }

    #[test]
    fn step_budget_exhaustion_stops_without_advancing() {
        let mut sim = sim(loop_graph(3), 0, 2);
        assert_eq!(code(sim.run(10)), "GRAPH_SIMULATION_BUDGET_EXHAUSTED");
        assert_eq!(sim.steps(), 2);
        assert_eq!(sim.status(), Status::Running);
        assert_eq!(sim.pending(), ["t"]);
    }

    #[test]
    fn invalid_budgets_and_run_counts_are_rejected() {
        for budget in [0, MAX_STEPS + 1, u64::MAX] {
            let result = Simulator::new(
                branch_graph(),
                record(1),
                policy(),
                ConditionLimits::default(),
                budget,
            );
            assert_eq!(code(result), "GRAPH_SIMULATION_LIMIT_INVALID", "{budget}");
        }
        let mut sim = sim(branch_graph(), 1, 100);
        assert_eq!(code(sim.run(0)), "GRAPH_SIMULATION_LIMIT_INVALID");
        assert_eq!(
            code(sim.run(MAX_STEPS + 1)),
            "GRAPH_SIMULATION_LIMIT_INVALID"
        );
        assert_eq!(sim.steps(), 0);
    }

    #[test]
    fn oversized_record_is_rejected() {
        let limits = ConditionLimits {
            max_record_fields: 0,
            ..ConditionLimits::default()
        };
        let result = Simulator::new(branch_graph(), record(1), policy(), limits, 10);
        assert_eq!(code(result), "GRAPH_SIMULATION_LIMIT_INVALID");
    }

    #[test]
    fn oversized_graph_and_fanout_are_rejected() {
        let mut nodes = vec![
            SimNode::start("s", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ];
        for index in 0..(MAX_NODES - 1) {
            nodes.push(SimNode::task(&format!("t{index}"), "e").unwrap());
        }
        assert_eq!(code(SimGraph::new(nodes)), "GRAPH_SIMULATION_LIMIT_INVALID");
        let many: Vec<String> = (0..(MAX_TOKENS + 1))
            .map(|index| format!("b{index}"))
            .collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(
            code(SimNode::split("sp", &refs, "j")),
            "GRAPH_SIMULATION_LIMIT_INVALID"
        );
    }

    #[test]
    fn loop_limits_reuse_the_graph_loop_bounds() {
        use super::super::graph_loop::MAX_ITERATIONS;
        assert_eq!(
            code(SimNode::loop_node("l", "t", "e", 0)),
            "GRAPH_SIMULATION_LIMIT_INVALID"
        );
        assert_eq!(
            code(SimNode::loop_node("l", "t", "e", MAX_ITERATIONS + 1)),
            "GRAPH_SIMULATION_LIMIT_INVALID"
        );
        assert!(SimNode::loop_node("l", "t", "e", MAX_ITERATIONS).is_ok());
    }

    #[test]
    fn invalid_graphs_are_rejected() {
        let duplicate = SimGraph::new(vec![
            SimNode::start("s", "t").unwrap(),
            SimNode::task("t", "e").unwrap(),
            SimNode::task("t", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ]);
        assert_eq!(code(duplicate), "GRAPH_SIMULATION_INVALID");
        let dangling = SimGraph::new(vec![
            SimNode::start("s", "t").unwrap(),
            SimNode::task("t", "ghost").unwrap(),
            SimNode::end("e").unwrap(),
        ]);
        assert_eq!(code(dangling), "GRAPH_SIMULATION_INVALID");
        let two_starts = SimGraph::new(vec![
            SimNode::start("s", "t").unwrap(),
            SimNode::start("r", "t").unwrap(),
            SimNode::task("t", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ]);
        assert_eq!(code(two_starts), "GRAPH_SIMULATION_INVALID");
    }

    #[test]
    fn unknown_breakpoint_is_rejected_and_finished_sim_is_terminated() {
        let mut sim = sim(branch_graph(), 42, 100);
        assert_eq!(
            code(sim.set_breakpoint("ghost")),
            "GRAPH_SIMULATION_INVALID"
        );
        assert_eq!(sim.run(100).unwrap(), Status::Finished);
        assert_eq!(code(sim.step()), "GRAPH_SIMULATION_TERMINATED");
    }

    #[test]
    fn same_inputs_produce_identical_trace_and_inputs_stay_unchanged() {
        let graph = split_graph();
        let inputs = record(7);
        let mut first = Simulator::new(
            graph.clone(),
            inputs.clone(),
            policy(),
            ConditionLimits::default(),
            100,
        )
        .unwrap();
        let mut second = Simulator::new(
            graph.clone(),
            inputs.clone(),
            policy(),
            ConditionLimits::default(),
            100,
        )
        .unwrap();
        first.run(100).unwrap();
        second.run(100).unwrap();
        assert_eq!(first.trace(), second.trace());
        assert_eq!(first.steps(), second.steps());
        assert_eq!(first.graph(), &graph);
        assert_eq!(first.record(), inputs.as_slice());
    }

    #[test]
    fn failed_branch_retry_after_breakpoint_does_not_grow_trace() {
        let tied = BranchPlan::new(vec![
            Branch::guarded("b-b", "b", 10, guard("amt", 40)).unwrap(),
            Branch::guarded("b-a", "a", 10, guard("amt", 40)).unwrap(),
            Branch::fallback("b-fb", "d", 0).unwrap(),
        ])
        .unwrap();
        let graph = SimGraph::new(vec![
            SimNode::start("s", "c").unwrap(),
            SimNode::cond("c", tied).unwrap(),
            SimNode::task("a", "e").unwrap(),
            SimNode::task("b", "e").unwrap(),
            SimNode::task("d", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph, 42, 100);
        sim.set_breakpoint("c").unwrap();
        sim.step().unwrap();
        assert!(sim.step().unwrap().is_breakpoint());
        sim.resume();
        assert_eq!(code(sim.step()), "GRAPH_BRANCH_TIE");
        assert_eq!(code(sim.step()), "GRAPH_BRANCH_TIE");
        assert_eq!(sim.status(), Status::Running);
        assert_eq!(sim.steps(), 1);
        assert_eq!(sim.pending(), ["c"]);
        assert_eq!(events(&sim, "breakpoint"), 1);
        assert_eq!(sim.trace().len(), 2);
    }

    #[test]
    fn breakpoint_pauses_again_when_loop_revisits_node() {
        let mut sim = sim(loop_graph(2), 0, 100);
        sim.set_breakpoint("t").unwrap();
        sim.step().unwrap();
        sim.step().unwrap();
        assert!(sim.step().unwrap().is_breakpoint());
        assert_eq!(sim.steps(), 2);
        sim.resume();
        sim.step().unwrap();
        sim.step().unwrap();
        let hit = sim.step().unwrap();
        assert!(hit.is_breakpoint());
        assert_eq!(hit.node(), "t");
        assert_eq!(sim.steps(), 4);
        assert_eq!(sim.pending(), ["t"]);
        assert_eq!(events(&sim, "breakpoint"), 2);
        sim.resume();
        assert_eq!(sim.run(10).unwrap(), Status::Finished);
        assert_eq!(events(&sim, "breakpoint"), 2);
    }

    fn approval_plan(denied: bool) -> BranchPlan {
        let field = if denied { "secret" } else { "amt" };
        BranchPlan::new(vec![
            Branch::guarded("b-approve", "ok", 10, guard(field, 40)).unwrap(),
            Branch::fallback("b-retry", "retry", 0).unwrap(),
        ])
        .unwrap()
    }

    fn cross_product_graph(denied: bool) -> SimGraph {
        SimGraph::new(vec![
            SimNode::start("s", "sp").unwrap(),
            SimNode::split("sp", &["inv", "fin"], "j").unwrap(),
            SimNode::task("fin", "j").unwrap(),
            SimNode::task("inv", "j").unwrap(),
            SimNode::join("j", "c").unwrap(),
            SimNode::cond("c", approval_plan(denied)).unwrap(),
            SimNode::task("ok", "e").unwrap(),
            SimNode::task("retry", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap()
    }

    #[test]
    fn cross_product_split_approval_denied_retry_noop_restart_completes() {
        let mut denied = sim(cross_product_graph(true), 42, 100);
        denied.step().unwrap();
        denied.step().unwrap();
        assert_eq!(events(&denied, "split"), 1);
        assert_eq!(denied.pending(), ["fin", "inv"]);
        assert_eq!(denied.token_count(), 2);
        denied.step().unwrap();
        denied.step().unwrap();
        assert_eq!(denied.pending(), ["j", "j"]);
        assert_eq!(events(&denied, "joined"), 0);
        let first = denied.step().unwrap();
        assert_eq!(first.node(), "j");
        assert_eq!(events(&denied, "pending"), 1);
        assert_eq!(events(&denied, "joined"), 0);
        assert_eq!(events(&denied, "finished"), 0);
        assert_eq!(denied.status(), Status::Running);
        assert_eq!(denied.pending(), ["j"]);
        assert_eq!(denied.steps(), 5);
        let second = denied.step().unwrap();
        assert_eq!(second.node(), "j");
        assert_eq!(events(&denied, "joined"), 1);
        assert_eq!(events(&denied, "finished"), 0);
        assert_eq!(denied.pending(), ["c"]);
        assert_eq!(denied.steps(), 6);
        assert_eq!(code(denied.step()), "GRAPH_BRANCH_GUARD_DENIED");
        assert_eq!(denied.steps(), 6);
        assert_eq!(denied.trace().len(), 9);
        assert_eq!(denied.pending(), ["c"]);
        assert_eq!(code(denied.step()), "GRAPH_BRANCH_GUARD_DENIED");
        assert_eq!(code(denied.run(10)), "GRAPH_BRANCH_GUARD_DENIED");
        assert_eq!(denied.steps(), 6);
        assert_eq!(denied.trace().len(), 9);
        assert_eq!(events(&denied, "joined"), 1);
        assert_eq!(events(&denied, "finished"), 0);
        assert_eq!(denied.status(), Status::Running);
        assert!(chosen(&denied).is_empty());
        let mut approved = sim(cross_product_graph(false), 42, 100);
        assert_eq!(approved.run(100).unwrap(), Status::Finished);
        assert_eq!(approved.steps(), 9);
        assert_eq!(approved.trace().len(), 14);
        assert_eq!(
            chosen(&approved),
            vec![("b-approve".to_string(), "ok".to_string(), false)]
        );
        assert_eq!(events(&approved, "split"), 1);
        assert_eq!(events(&approved, "pending"), 1);
        assert_eq!(events(&approved, "joined"), 1);
        assert_eq!(events(&approved, "finished"), 1);
        assert_eq!(
            approved
                .trace()
                .iter()
                .filter(
                    |event| matches!(event, TraceEvent::Executed { node } if node.as_str() == "ok")
                )
                .count(),
            1
        );
        assert!(approved.pending().is_empty());
        let mut refused = sim(cross_product_graph(false), 1, 100);
        assert_eq!(refused.run(100).unwrap(), Status::Finished);
        assert_eq!(refused.steps(), 9);
        assert_eq!(
            chosen(&refused),
            vec![("b-retry".to_string(), "retry".to_string(), true)]
        );
        assert_eq!(events(&refused, "joined"), 1);
        assert_eq!(events(&refused, "finished"), 1);
        assert!(refused.pending().is_empty());
    }

    #[test]
    fn pinned_subflow_pauses_without_fixture_then_simulates_fixture() {
        let digest = "a".repeat(64);
        let pin = SimSubflowPin::new("child", 2, &digest).unwrap();
        assert_eq!(pin.workflow_id(), "child");
        assert_eq!(pin.version(), 2);
        assert_eq!(pin.digest(), digest.as_str());
        assert_eq!(
            code(SimSubflowPin::new("child", 0, &digest)),
            "GRAPH_SIMULATION_SUBFLOW_PIN_INVALID"
        );
        assert_eq!(
            code(SimSubflowPin::new("bad id", 1, &digest)),
            "GRAPH_SIMULATION_SUBFLOW_PIN_INVALID"
        );
        assert_eq!(
            code(SimSubflowPin::new("child", 1, "xyz")),
            "GRAPH_SIMULATION_SUBFLOW_PIN_INVALID"
        );
        assert_eq!(
            code(SimSubflowPin::new("child", 1, &"A".repeat(64))),
            "GRAPH_SIMULATION_SUBFLOW_PIN_INVALID"
        );
        let graph = SimGraph::new(vec![
            SimNode::start("s", "sub").unwrap(),
            SimNode::subflow("sub", "e", pin.clone()).unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        assert_eq!(graph.node("sub").and_then(SimNode::pin), Some(&pin));
        let mut sim = sim(graph.clone(), 0, 100);
        sim.step().unwrap();
        let paused = sim.step().unwrap();
        assert_eq!(paused.node(), "sub");
        assert_eq!(paused.status(), Status::Paused);
        assert!(!paused.is_breakpoint());
        assert_eq!(sim.status(), Status::Paused);
        assert!(sim.is_paused());
        assert_eq!(sim.paused_node(), Some("sub"));
        assert_eq!(sim.subflow_waiting_node(), Some("sub"));
        assert_eq!(sim.steps(), 1);
        assert_eq!(sim.pending(), ["sub"]);
        sim.step().unwrap();
        assert_eq!(sim.run(10).unwrap(), Status::Paused);
        assert_eq!(sim.steps(), 1);
        assert_eq!(sim.pending(), ["sub"]);
        assert_eq!(
            sim.trace()
                .iter()
                .filter(|event| matches!(event, TraceEvent::SubflowPaused { .. }))
                .count(),
            1
        );
        let child_graph = SimGraph::new(vec![
            SimNode::start("cs", "ct").unwrap(),
            SimNode::task("ct", "ce").unwrap(),
            SimNode::end("ce").unwrap(),
        ])
        .unwrap();
        let alien = SimSubflowPin::new("child", 2, &"b".repeat(64)).unwrap();
        sim.add_subflow_fixture(SubflowFixture::new(alien, child_graph.clone()).unwrap())
            .unwrap();
        sim.resume();
        let still = sim.step().unwrap();
        assert_eq!(still.status(), Status::Paused);
        assert_eq!(sim.subflow_waiting_node(), Some("sub"));
        assert_eq!(sim.steps(), 1);
        sim.add_subflow_fixture(SubflowFixture::new(pin.clone(), child_graph).unwrap())
            .unwrap();
        assert_eq!(
            code(sim.add_subflow_fixture(SubflowFixture::new(pin.clone(), graph.clone()).unwrap())),
            "GRAPH_SIMULATION_INVALID"
        );
        sim.resume();
        assert_eq!(sim.run(10).unwrap(), Status::Finished);
        assert_eq!(sim.subflow_waiting_node(), None);
        assert_eq!(sim.steps(), 6);
        assert!(sim.pending().is_empty());
        assert_eq!(sim.last_node(), Some("e"));
        assert_eq!(
            sim.trace()
                .iter()
                .filter_map(|event| match event {
                    TraceEvent::SubflowCompleted { steps, .. } => Some(*steps),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            [3]
        );
        assert_eq!(events(&sim, "finished"), 1);
    }

    #[test]
    fn subflow_pause_retry_after_resume_does_not_grow_trace() {
        let pin = SimSubflowPin::new("child", 2, &"a".repeat(64)).unwrap();
        let graph = SimGraph::new(vec![
            SimNode::start("s", "sub").unwrap(),
            SimNode::subflow("sub", "e", pin.clone()).unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let child_graph = SimGraph::new(vec![
            SimNode::start("cs", "ct").unwrap(),
            SimNode::task("ct", "ce").unwrap(),
            SimNode::end("ce").unwrap(),
        ])
        .unwrap();
        let pauses = |sim: &Simulator| {
            sim.trace()
                .iter()
                .filter(|event| matches!(event, TraceEvent::SubflowPaused { .. }))
                .count()
        };
        let mut sim = sim(graph, 0, 100);
        sim.set_breakpoint("sub").unwrap();
        sim.step().unwrap();
        let hit = sim.step().unwrap();
        assert!(hit.is_breakpoint());
        assert_eq!(sim.steps(), 1);
        assert_eq!(sim.pending(), ["sub"]);
        assert_eq!(sim.subflow_waiting_node(), None);
        sim.resume();
        let paused = sim.step().unwrap();
        assert_eq!(paused.status(), Status::Paused);
        assert!(!paused.is_breakpoint());
        assert_eq!(sim.subflow_waiting_node(), Some("sub"));
        assert_eq!(pauses(&sim), 1);
        sim.resume();
        assert_eq!(sim.step().unwrap().status(), Status::Paused);
        assert_eq!(pauses(&sim), 1);
        assert_eq!(sim.steps(), 1);
        assert_eq!(sim.pending(), ["sub"]);
        let alien = SimSubflowPin::new("child", 2, &"b".repeat(64)).unwrap();
        sim.add_subflow_fixture(SubflowFixture::new(alien, child_graph.clone()).unwrap())
            .unwrap();
        sim.resume();
        assert_eq!(sim.step().unwrap().status(), Status::Paused);
        assert_eq!(pauses(&sim), 1);
        sim.add_subflow_fixture(SubflowFixture::new(pin, child_graph).unwrap())
            .unwrap();
        sim.resume();
        assert_eq!(sim.run(10).unwrap(), Status::Finished);
        assert_eq!(pauses(&sim), 1);
        assert_eq!(events(&sim, "breakpoint"), 1);
        assert_eq!(events(&sim, "finished"), 1);
        assert_eq!(sim.steps(), 6);
        assert!(sim.pending().is_empty());
        assert_eq!(
            sim.trace()
                .iter()
                .filter_map(|event| match event {
                    TraceEvent::SubflowCompleted { steps, .. } => Some(*steps),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            [3]
        );
    }

    #[test]
    fn repeated_paused_nested_subflow_steps_hit_parent_budget() {
        let child_pin = SimSubflowPin::new("child", 1, &"a".repeat(64)).unwrap();
        let grand_pin = SimSubflowPin::new("grandchild", 1, &"b".repeat(64)).unwrap();
        let child_graph = SimGraph::new(vec![
            SimNode::start("cs", "csub").unwrap(),
            SimNode::subflow("csub", "ce", grand_pin).unwrap(),
            SimNode::end("ce").unwrap(),
        ])
        .unwrap();
        let graph = SimGraph::new(vec![
            SimNode::start("s", "sub").unwrap(),
            SimNode::subflow("sub", "e", child_pin.clone()).unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph, 0, 5);
        sim.add_subflow_fixture(SubflowFixture::new(child_pin, child_graph).unwrap())
            .unwrap();
        sim.step().unwrap();
        assert_eq!(sim.steps(), 1);
        let paused = sim.step().unwrap();
        assert_eq!(paused.status(), Status::Paused);
        assert_eq!(sim.steps(), 2);
        assert_eq!(sim.pending(), ["sub"]);
        sim.resume();
        assert_eq!(sim.step().unwrap().status(), Status::Paused);
        assert_eq!(sim.steps(), 3);
        sim.resume();
        assert_eq!(sim.step().unwrap().status(), Status::Paused);
        assert_eq!(sim.steps(), 4);
        sim.resume();
        assert_eq!(code(sim.step()), "GRAPH_SIMULATION_BUDGET_EXHAUSTED");
        assert_eq!(sim.steps(), 4);
        assert_eq!(sim.pending(), ["sub"]);
        assert_eq!(sim.status(), Status::Running);
        assert_eq!(
            sim.trace()
                .iter()
                .filter(|event| matches!(
                    event,
                    TraceEvent::SubflowCompleted { .. } | TraceEvent::Finished { .. }
                ))
                .count(),
            0
        );
    }

    #[test]
    fn run_slice_counts_subflow_steps_and_resume_preserves_budget() {
        let pin = SimSubflowPin::new("child", 2, &"a".repeat(64)).unwrap();
        let graph = SimGraph::new(vec![
            SimNode::start("s", "sub").unwrap(),
            SimNode::subflow("sub", "e", pin.clone()).unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let child_graph = SimGraph::new(vec![
            SimNode::start("cs", "ct").unwrap(),
            SimNode::task("ct", "ce").unwrap(),
            SimNode::end("ce").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph.clone(), 0, 100);
        sim.add_subflow_fixture(SubflowFixture::new(pin.clone(), child_graph.clone()).unwrap())
            .unwrap();
        sim.set_breakpoint("e").unwrap();
        sim.step().unwrap();
        assert_eq!(sim.steps(), 1);
        assert_eq!(sim.run(2).unwrap(), Status::Running);
        assert_eq!(sim.steps(), 5);
        assert_eq!(sim.pending(), ["e"]);
        assert_eq!(sim.run(10).unwrap(), Status::Paused);
        assert_eq!(sim.steps(), 5);
        assert_eq!(events(&sim, "breakpoint"), 1);
        sim.step().unwrap();
        assert_eq!(sim.steps(), 5);
        sim.resume();
        assert_eq!(sim.steps(), 5);
        assert_eq!(sim.max_steps(), 100);
        assert_eq!(sim.run(10).unwrap(), Status::Finished);
        assert_eq!(sim.steps(), 6);
        assert!(sim.pending().is_empty());
        let mut straight = self::sim(graph, 0, 100);
        straight
            .add_subflow_fixture(SubflowFixture::new(pin, child_graph).unwrap())
            .unwrap();
        assert_eq!(straight.run(100).unwrap(), Status::Finished);
        assert_eq!(straight.steps(), sim.steps());
        let trace: Vec<TraceEvent> = sim
            .trace()
            .iter()
            .filter(|event| !matches!(event, TraceEvent::BreakpointHit { .. }))
            .cloned()
            .collect();
        assert_eq!(trace, straight.trace());
    }

    #[test]
    fn unknown_action_fails_closed_until_registered() {
        let graph = SimGraph::new(vec![
            SimNode::start("s", "t").unwrap(),
            SimNode::action_task("t", "e", "charge.card").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        assert_eq!(graph.node("t").and_then(SimNode::action), Some("charge.card"));
        let mut sim = sim(graph, 0, 100);
        sim.step().unwrap();
        assert_eq!(code(sim.step()), "GRAPH_SIMULATION_ACTION_UNKNOWN");
        assert_eq!(sim.steps(), 1);
        assert_eq!(sim.pending(), ["t"]);
        assert_eq!(sim.trace().len(), 1);
        assert_eq!(code(sim.step()), "GRAPH_SIMULATION_ACTION_UNKNOWN");
        assert_eq!(sim.steps(), 1);
        assert!(!sim.knows_action("charge.card"));
        sim.register_action("charge.card").unwrap();
        assert!(sim.knows_action("charge.card"));
        assert_eq!(sim.run(10).unwrap(), Status::Finished);
        assert_eq!(events(&sim, "finished"), 1);
        assert_eq!(
            code(SimNode::action_task("t", "e", "bad action")),
            "GRAPH_SIMULATION_INVALID"
        );
    }

    #[test]
    fn unknown_action_inside_subflow_fixture_fails_closed_until_registered_on_parent() {
        let pin = SimSubflowPin::new("child", 1, &"c".repeat(64)).unwrap();
        let graph = SimGraph::new(vec![
            SimNode::start("s", "sub").unwrap(),
            SimNode::subflow("sub", "e", pin.clone()).unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let child_graph = SimGraph::new(vec![
            SimNode::start("cs", "ct").unwrap(),
            SimNode::action_task("ct", "ce", "charge.card").unwrap(),
            SimNode::end("ce").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph, 0, 100);
        sim.add_subflow_fixture(SubflowFixture::new(pin, child_graph).unwrap())
            .unwrap();
        sim.step().unwrap();
        assert_eq!(code(sim.step()), "GRAPH_SIMULATION_ACTION_UNKNOWN");
        assert_eq!(sim.steps(), 2);
        assert_eq!(sim.pending(), ["sub"]);
        assert_eq!(sim.trace().len(), 1);
        assert_eq!(sim.status(), Status::Running);
        assert_eq!(sim.subflow_waiting_node(), None);
        assert_eq!(code(sim.step()), "GRAPH_SIMULATION_ACTION_UNKNOWN");
        assert_eq!(sim.steps(), 3);
        assert_eq!(sim.pending(), ["sub"]);
        assert_eq!(sim.trace().len(), 1);
        assert_eq!(
            sim.trace()
                .iter()
                .filter(|event| matches!(event, TraceEvent::SubflowCompleted { .. }))
                .count(),
            0
        );
        sim.register_action("charge.card").unwrap();
        assert_eq!(sim.run(10).unwrap(), Status::Finished);
        assert_eq!(sim.steps(), 8);
        assert!(sim.pending().is_empty());
        assert_eq!(
            sim.trace()
                .iter()
                .filter(|event| matches!(event, TraceEvent::SubflowCompleted { steps, .. } if *steps == 3))
                .count(),
            1
        );
        assert_eq!(
            sim.trace()
                .iter()
                .filter(|event| matches!(event, TraceEvent::Executed { .. }))
                .count(),
            3
        );
    }

    #[test]
    fn parallel_replay_is_identical_under_permuted_construction() {
        fn graph(reverse: bool) -> SimGraph {
            let branches = if reverse {
                vec![
                    Branch::fallback("b-retry", "retry", 0).unwrap(),
                    Branch::guarded("b-approve", "ok", 10, guard("amt", 40)).unwrap(),
                ]
            } else {
                vec![
                    Branch::guarded("b-approve", "ok", 10, guard("amt", 40)).unwrap(),
                    Branch::fallback("b-retry", "retry", 0).unwrap(),
                ]
            };
            let targets: [&str; 2] = if reverse {
                ["inv", "fin"]
            } else {
                ["fin", "inv"]
            };
            let mut nodes = vec![
                SimNode::start("s", "sp").unwrap(),
                SimNode::split("sp", &targets, "j").unwrap(),
                SimNode::task("fin", "j").unwrap(),
                SimNode::task("inv", "j").unwrap(),
                SimNode::join("j", "c").unwrap(),
                SimNode::cond("c", BranchPlan::new(branches).unwrap()).unwrap(),
                SimNode::task("ok", "e").unwrap(),
                SimNode::task("retry", "e").unwrap(),
                SimNode::end("e").unwrap(),
            ];
            if reverse {
                nodes.reverse();
            }
            SimGraph::new(nodes).unwrap()
        }

        fn run(reverse: bool) -> Simulator {
            let mut record = vec![
                ("amt".to_string(), ConditionValue::Integer(42)),
                ("note".to_string(), ConditionValue::Text("x".to_string())),
            ];
            if reverse {
                record.reverse();
            }
            let mut sim = Simulator::new(
                graph(reverse),
                record,
                ConditionFieldPolicy::new(&["amt", "note"]),
                ConditionLimits::default(),
                100,
            )
            .unwrap();
            assert_eq!(sim.run(100).unwrap(), Status::Finished);
            sim
        }

        let first = run(false);
        let second = run(true);
        assert_eq!(first.trace(), second.trace());
        assert_eq!(first.steps(), second.steps());
        assert_eq!(first.pending(), second.pending());
        assert_eq!(first.status(), second.status());
        assert_eq!(chosen(&first), chosen(&second));
        assert_eq!(
            chosen(&first),
            vec![("b-approve".to_string(), "ok".to_string(), false)]
        );
    }

    #[test]
    fn trace_growth_stays_within_bound_on_breakpoint_cycle() {
        let graph = SimGraph::new(vec![
            SimNode::start("s", "a").unwrap(),
            SimNode::task("a", "b").unwrap(),
            SimNode::task("b", "a").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph, 0, MAX_STEPS);
        sim.set_breakpoint("a").unwrap();
        let mut hits = 0usize;
        loop {
            match sim.run(100) {
                Ok(Status::Paused) => {
                    hits += 1;
                    sim.resume();
                }
                Ok(Status::Running) => {}
                Ok(Status::Finished) => break,
                Err(error) => {
                    assert_eq!(error.code, "GRAPH_SIMULATION_BUDGET_EXHAUSTED");
                    break;
                }
            }
            assert!(sim.trace().len() <= MAX_TRACE_EVENTS);
        }
        assert_eq!(sim.steps(), MAX_STEPS);
        assert!(sim.trace().len() <= MAX_TRACE_EVENTS);
        assert!(hits > 0);
        let len = sim.trace().len();
        assert_eq!(code(sim.step()), "GRAPH_SIMULATION_BUDGET_EXHAUSTED");
        assert_eq!(sim.trace().len(), len);
    }

    #[test]
    fn breakpoint_inside_nested_subflow_pauses_before_action_and_resume_skips_once() {
        let pin = SimSubflowPin::new("child", 1, &"c".repeat(64)).unwrap();
        let graph = SimGraph::new(vec![
            SimNode::start("s", "sub").unwrap(),
            SimNode::subflow("sub", "e", pin.clone()).unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let child_graph = SimGraph::new(vec![
            SimNode::start("cs", "ct").unwrap(),
            SimNode::action_task("ct", "ce", "charge.card").unwrap(),
            SimNode::end("ce").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph, 0, 100);
        sim.register_action("charge.card").unwrap();
        sim.add_subflow_fixture(SubflowFixture::new(pin, child_graph).unwrap())
            .unwrap();
        sim.set_breakpoint("ct").unwrap();
        sim.step().unwrap();
        let hit = sim.step().unwrap();
        assert!(hit.is_breakpoint());
        assert_eq!(sim.status(), Status::Paused);
        assert_eq!(sim.steps(), 2);
        assert_eq!(sim.pending(), ["sub"]);
        assert_eq!(sim.paused_node(), Some("sub"));
        assert_eq!(
            sim.trace()
                .iter()
                .filter(|event| matches!(
                    event,
                    TraceEvent::BreakpointHit { node } if node.as_str() == "ct"
                ))
                .count(),
            1
        );
        assert_eq!(
            sim.trace()
                .iter()
                .filter(|event| matches!(event, TraceEvent::SubflowCompleted { .. }))
                .count(),
            0
        );
        sim.step().unwrap();
        assert_eq!(sim.steps(), 2);
        sim.resume();
        assert_eq!(sim.run(10).unwrap(), Status::Finished);
        assert_eq!(sim.steps(), 6);
        assert!(sim.pending().is_empty());
        assert_eq!(events(&sim, "breakpoint"), 1);
        assert_eq!(events(&sim, "finished"), 1);
        assert_eq!(
            sim.trace()
                .iter()
                .filter_map(|event| match event {
                    TraceEvent::SubflowCompleted { steps, .. } => Some(*steps),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            [3]
        );
    }

    #[test]
    fn two_breakpoints_inside_one_subflow_each_pause_once() {
        let pin = SimSubflowPin::new("child", 1, &"c".repeat(64)).unwrap();
        let graph = SimGraph::new(vec![
            SimNode::start("s", "sub").unwrap(),
            SimNode::subflow("sub", "e", pin.clone()).unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let child_graph = SimGraph::new(vec![
            SimNode::start("cs", "c1").unwrap(),
            SimNode::task("c1", "c2").unwrap(),
            SimNode::task("c2", "ce").unwrap(),
            SimNode::end("ce").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph.clone(), 0, 100);
        sim.add_subflow_fixture(SubflowFixture::new(pin.clone(), child_graph.clone()).unwrap())
            .unwrap();
        sim.set_breakpoint("c1").unwrap();
        sim.set_breakpoint("c2").unwrap();
        sim.step().unwrap();
        let first = sim.step().unwrap();
        assert!(first.is_breakpoint());
        assert_eq!(sim.steps(), 2);
        sim.resume();
        let second = sim.step().unwrap();
        assert!(second.is_breakpoint());
        assert_eq!(sim.steps(), 3);
        assert_eq!(events(&sim, "breakpoint"), 2);
        sim.resume();
        assert_eq!(sim.run(10).unwrap(), Status::Finished);
        assert_eq!(sim.steps(), 7);
        assert_eq!(events(&sim, "breakpoint"), 2);
        let mut straight = self::sim(graph, 0, 100);
        straight
            .add_subflow_fixture(SubflowFixture::new(pin, child_graph).unwrap())
            .unwrap();
        assert_eq!(straight.run(100).unwrap(), Status::Finished);
        assert_eq!(straight.steps(), sim.steps());
        let trace: Vec<TraceEvent> = sim
            .trace()
            .iter()
            .filter(|event| !matches!(event, TraceEvent::BreakpointHit { .. }))
            .cloned()
            .collect();
        assert_eq!(trace, straight.trace());
    }

    #[test]
    fn shared_id_breakpoint_scoped_to_owning_graph() {
        let pin = SimSubflowPin::new("child", 1, &"d".repeat(64)).unwrap();
        let graph = SimGraph::new(vec![
            SimNode::start("s", "sub").unwrap(),
            SimNode::subflow("sub", "x", pin.clone()).unwrap(),
            SimNode::task("x", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let child_graph = SimGraph::new(vec![
            SimNode::start("cs", "ct").unwrap(),
            SimNode::task("ct", "e").unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph, 0, 100);
        sim.add_subflow_fixture(SubflowFixture::new(pin, child_graph).unwrap())
            .unwrap();
        sim.set_breakpoint("e").unwrap();
        sim.step().unwrap();
        assert_eq!(sim.run(10).unwrap(), Status::Paused);
        assert_eq!(sim.steps(), 6);
        assert_eq!(sim.pending(), ["e"]);
        assert_eq!(events(&sim, "breakpoint"), 1);
        assert_eq!(
            sim.trace()
                .iter()
                .filter(|event| matches!(event, TraceEvent::SubflowCompleted { .. }))
                .count(),
            1
        );
        sim.resume();
        assert_eq!(sim.run(10).unwrap(), Status::Finished);
        assert_eq!(sim.steps(), 7);
        assert_eq!(events(&sim, "breakpoint"), 1);
    }

    #[test]
    fn breakpoint_inside_grandchild_subflow_resume_reaches_completion() {
        let child_pin = SimSubflowPin::new("child", 1, &"a".repeat(64)).unwrap();
        let grand_pin = SimSubflowPin::new("grandchild", 1, &"b".repeat(64)).unwrap();
        let grand_graph = SimGraph::new(vec![
            SimNode::start("gs", "gt").unwrap(),
            SimNode::action_task("gt", "ge", "charge.card").unwrap(),
            SimNode::end("ge").unwrap(),
        ])
        .unwrap();
        let child_graph = SimGraph::new(vec![
            SimNode::start("cs", "csub").unwrap(),
            SimNode::subflow("csub", "ce", grand_pin.clone()).unwrap(),
            SimNode::end("ce").unwrap(),
        ])
        .unwrap();
        let graph = SimGraph::new(vec![
            SimNode::start("s", "sub").unwrap(),
            SimNode::subflow("sub", "e", child_pin.clone()).unwrap(),
            SimNode::end("e").unwrap(),
        ])
        .unwrap();
        let mut sim = sim(graph, 0, 100);
        sim.register_action("charge.card").unwrap();
        sim.add_subflow_fixture(SubflowFixture::new(child_pin, child_graph).unwrap())
            .unwrap();
        sim.add_subflow_fixture(SubflowFixture::new(grand_pin, grand_graph).unwrap())
            .unwrap();
        sim.set_breakpoint("gt").unwrap();
        sim.step().unwrap();
        let paused = sim.step().unwrap();
        assert!(paused.is_breakpoint());
        assert_eq!(paused.status(), Status::Paused);
        assert_eq!(sim.steps(), 3);
        assert_eq!(
            sim.trace()
                .iter()
                .filter(|event| matches!(
                    event,
                    TraceEvent::BreakpointHit { node } if node.as_str() == "gt"
                ))
                .count(),
            1
        );
        assert_eq!(sim.pending(), ["sub"]);
        assert_eq!(
            sim.trace()
                .iter()
                .filter(|event| matches!(event, TraceEvent::SubflowCompleted { .. }))
                .count(),
            0
        );
        sim.resume();
        assert_eq!(sim.run(50).unwrap(), Status::Finished);
        assert_eq!(sim.steps(), 9);
        assert_eq!(events(&sim, "breakpoint"), 1);
        assert!(sim.pending().is_empty());
        assert_eq!(
            sim.trace()
                .iter()
                .filter_map(|event| match event {
                    TraceEvent::SubflowCompleted { steps, .. } => Some(*steps),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            [6]
        );
    }
}
