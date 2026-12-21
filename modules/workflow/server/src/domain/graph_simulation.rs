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
pub const MAX_ID_CHARS: usize = 128;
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
            if node.kind == Kind::Condition {
                if let Some(plan) = &node.plan {
                    for branch in plan.branches() {
                        if self.node(branch.target()).is_none() {
                            return Err(invalid());
                        }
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
    finished: bool,
    last_node: Option<String>,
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
            finished: false,
            last_node: None,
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
        } else if self.paused.is_some() {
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
        self.paused.is_some()
    }

    pub fn last_node(&self) -> Option<&str> {
        self.last_node.as_deref()
    }

    pub fn paused_node(&self) -> Option<&str> {
        self.paused.as_ref().map(|(_, node)| node.as_str())
    }

    pub fn breakpoints(&self) -> &BTreeSet<String> {
        &self.breakpoints
    }

    pub fn set_breakpoint(&mut self, node: &str) -> Result<(), BusinessError> {
        if !valid_id(node) || self.graph.node(node).is_none() {
            return Err(invalid());
        }
        if self.breakpoints.len() >= MAX_NODES && !self.breakpoints.contains(node) {
            return Err(limit_invalid());
        }
        self.breakpoints.insert(node.to_owned());
        Ok(())
    }

    pub fn clear_breakpoint(&mut self, node: &str) -> bool {
        self.breakpoints.remove(node)
    }

    pub fn clear_breakpoints(&mut self) {
        self.breakpoints.clear();
    }

    pub fn resume(&mut self) {
        if let Some(paused) = self.paused.take() {
            self.skip_breakpoint = Some(paused);
        }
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
        let token = self.tokens.first().cloned().ok_or_else(invalid)?;
        let node = self.graph.node(&token.node).cloned().ok_or_else(invalid)?;
        let skip = self.skip_breakpoint.clone();
        let skipping =
            matches!(&skip, Some((id, node)) if *id == token.id && *node == token.node);
        if matches!(&skip, Some((id, node)) if *id == token.id && *node != token.node) {
            self.skip_breakpoint = None;
        }
        if self.breakpoints.contains(&token.node) && !skipping {
            self.paused = Some((token.id, token.node.clone()));
            self.trace.push(TraceEvent::BreakpointHit {
                node: token.node.clone(),
            });
            self.last_node = Some(token.node.clone());
            return Ok(self.outcome(&token.node, true));
        }
        match node.kind {
            Kind::Start | Kind::Task => {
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
                self.trace.push(TraceEvent::Finished {
                    node: node.id.clone(),
                });
                self.last_node = Some(node.id.clone());
                if self.tokens.is_empty() {
                    self.finished = true;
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
        let (join_id, activation, branch) = token
            .stack
            .last()
            .cloned()
            .ok_or_else(invalid)?;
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

    pub fn run(&mut self, max_steps: u64) -> Result<Status, BusinessError> {
        if max_steps == 0 || max_steps > MAX_STEPS {
            return Err(limit_invalid());
        }
        let mut done = 0u64;
        while done < max_steps {
            if self.status() != Status::Running {
                break;
            }
            let outcome = self.step()?;
            if outcome.is_breakpoint() {
                break;
            }
            done += 1;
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
        let mut limits = ConditionLimits::default();
        limits.max_record_fields = 0;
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
}
