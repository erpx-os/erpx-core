use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fmt;

use dioxus::prelude::*;

use crate::graph_editor::{
    split_join_of, validate_graph, GraphDocumentView, GraphEdgeKind, GraphEdgeView,
    GraphNodeKind, GraphValidationError,
};

pub const DEBUG_MAX_STEPS: u64 = 1024;
pub const DEBUG_MAX_LOOP_ITERATIONS: u32 = 128;
pub const DEBUG_DEFAULT_STEPS: u64 = 256;
pub const DEBUG_DEFAULT_LOOP_ITERATIONS: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DebugLimits {
    pub max_steps: u64,
    pub max_loop_iterations: u32,
}

impl Default for DebugLimits {
    fn default() -> Self {
        Self {
            max_steps: DEBUG_DEFAULT_STEPS,
            max_loop_iterations: DEBUG_DEFAULT_LOOP_ITERATIONS,
        }
    }
}

impl DebugLimits {
    pub fn new(max_steps: u64, max_loop_iterations: u32) -> Result<Self, GraphDebugError> {
        if max_steps == 0
            || max_steps > DEBUG_MAX_STEPS
            || max_loop_iterations == 0
            || max_loop_iterations > DEBUG_MAX_LOOP_ITERATIONS
        {
            return Err(GraphDebugError::InvalidLimits);
        }
        Ok(Self {
            max_steps,
            max_loop_iterations,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugInput {
    choices: Vec<(String, String)>,
    limits: DebugLimits,
}

impl Default for DebugInput {
    fn default() -> Self {
        Self {
            choices: Vec::new(),
            limits: DebugLimits::default(),
        }
    }
}

impl DebugInput {
    pub fn new(
        choices: Vec<(String, String)>,
        limits: DebugLimits,
    ) -> Result<Self, GraphDebugError> {
        DebugLimits::new(limits.max_steps, limits.max_loop_iterations)?;
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for (node, edge) in &choices {
            if node.is_empty() || edge.is_empty() || !seen.insert(node.as_str()) {
                return Err(GraphDebugError::InvalidChoice(node.clone()));
            }
        }
        Ok(Self { choices, limits })
    }

    pub fn with_limits(limits: DebugLimits) -> Result<Self, GraphDebugError> {
        Self::new(Vec::new(), limits)
    }

    pub fn choices(&self) -> &[(String, String)] {
        &self.choices
    }

    pub fn limits(&self) -> DebugLimits {
        self.limits
    }

    fn choice_for(&self, node: &str) -> Option<&str> {
        self.choices
            .iter()
            .find(|(candidate, _)| candidate == node)
            .map(|(_, edge)| edge.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphDebugError {
    InvalidGraph(GraphValidationError),
    InvalidLimits,
    InvalidChoice(String),
    UnknownNode(String),
    BudgetExhausted,
    Terminated,
    Stuck(String),
    UnsupportedShape(String),
}

pub fn graph_debug_error_copy(error: &GraphDebugError) -> String {
    match error {
        GraphDebugError::InvalidGraph(inner) => format!("{inner}"),
        GraphDebugError::InvalidLimits => {
            "Provide step and loop counts within the simulation limits.".to_owned()
        }
        GraphDebugError::InvalidChoice(node) => {
            format!("The projected branch choice for {node} does not name an outgoing connection.")
        }
        GraphDebugError::UnknownNode(node) => format!("Unknown node id: {node}"),
        GraphDebugError::BudgetExhausted => "The simulation step budget is exhausted.".to_owned(),
        GraphDebugError::Terminated => "The simulation has already finished.".to_owned(),
        GraphDebugError::Stuck(node) => format!("Stopped at {node} with no outgoing connection."),
        GraphDebugError::UnsupportedShape(node) => {
            format!("The projected graph has an unsupported parallel shape at {node}.")
        }
    }
}

impl fmt::Display for GraphDebugError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", graph_debug_error_copy(self))
    }
}

impl std::error::Error for GraphDebugError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugStatus {
    Running,
    Paused,
    Finished,
    Stopped,
    Failed,
}

impl DebugStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Paused => "Paused at breakpoint",
            Self::Finished => "Finished",
            Self::Stopped => "Stopped at loop bound",
            Self::Failed => "Failed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugEvent {
    Executed {
        node: String,
        kind: GraphNodeKind,
        via_edge: Option<String>,
        visit: u32,
    },
    BranchChosen {
        node: String,
        edge: String,
        target: String,
    },
    Forked {
        node: String,
        edges: Vec<String>,
    },
    Joined {
        node: String,
        edges: Vec<String>,
    },
    BreakpointHit {
        node: String,
    },
    LoopBound {
        node: String,
    },
    Finished {
        node: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugOutcome {
    node: String,
    status: DebugStatus,
    breakpoint: bool,
    loop_bound: bool,
}

impl DebugOutcome {
    pub fn node(&self) -> &str {
        &self.node
    }

    pub fn status(&self) -> DebugStatus {
        self.status
    }

    pub fn is_breakpoint(&self) -> bool {
        self.breakpoint
    }

    pub fn is_loop_bound(&self) -> bool {
        self.loop_bound
    }

    pub fn is_finished(&self) -> bool {
        self.status == DebugStatus::Finished
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphDebugState {
    document: GraphDocumentView,
    input: DebugInput,
    current: String,
    via_edge: Option<String>,
    visits: HashMap<String, u32>,
    trace: Vec<DebugEvent>,
    steps: u64,
    breakpoints: BTreeSet<String>,
    paused: bool,
    skip_breakpoint: bool,
    finished: bool,
    stopped: bool,
    error: Option<GraphDebugError>,
    pending: VecDeque<(String, Option<String>, Option<String>)>,
    arrivals: HashMap<String, BTreeSet<String>>,
    join_edges: HashMap<String, Vec<String>>,
    branch: Option<String>,
    splits: HashMap<String, Vec<(String, String)>>,
    joins: HashMap<String, Vec<String>>,
    join_split: HashMap<String, String>,
}

fn outgoing<'a>(document: &'a GraphDocumentView, node: &str) -> Vec<&'a GraphEdgeView> {
    let mut edges: Vec<&GraphEdgeView> = document
        .edges
        .iter()
        .filter(|edge| edge.from == node)
        .collect();
    edges.sort_by(|left, right| left.id.cmp(&right.id));
    edges
}

fn check_choices(document: &GraphDocumentView, input: &DebugInput) -> Result<(), GraphDebugError> {
    for (node, edge_id) in input.choices() {
        let valid = document
            .node(node)
            .is_some_and(|candidate| candidate.kind == GraphNodeKind::Condition)
            && document.edges.iter().any(|edge| {
                &edge.id == edge_id && &edge.from == node && edge.kind == GraphEdgeKind::Next
            });
        if !valid {
            return Err(GraphDebugError::InvalidChoice(node.clone()));
        }
    }
    Ok(())
}

fn next_out(document: &GraphDocumentView, node: &str) -> Vec<(String, String)> {
    outgoing(document, node)
        .into_iter()
        .filter(|edge| edge.kind == GraphEdgeKind::Next)
        .map(|edge| (edge.id.clone(), edge.to.clone()))
        .collect()
}

fn check_parallel(
    document: &GraphDocumentView,
) -> Result<
    (
        HashMap<String, Vec<(String, String)>>,
        HashMap<String, Vec<String>>,
        HashMap<String, String>,
    ),
    GraphDebugError,
> {
    let mut splits: HashMap<String, Vec<(String, String)>> = HashMap::new();
    let mut joins: HashMap<String, Vec<String>> = HashMap::new();
    let mut join_split: HashMap<String, String> = HashMap::new();
    for node in &document.nodes {
        if node.kind != GraphNodeKind::Split {
            continue;
        }
        let split_id = node.id.clone();
        let err = || GraphDebugError::UnsupportedShape(split_id.clone());
        let invalid = || {
            GraphDebugError::InvalidGraph(GraphValidationError::InvalidConfig(split_id.clone()))
        };
        let config = node.config.as_ref().ok_or_else(invalid)?;
        let join_id = split_join_of(&split_id, config).ok_or_else(invalid)?;
        document
            .node(&join_id)
            .filter(|candidate| candidate.kind == GraphNodeKind::Join)
            .ok_or_else(invalid)?;
        let outs = next_out(document, &split_id);
        if outs.len() < 2 {
            return Err(err());
        }
        if joins.contains_key(&join_id) {
            return Err(err());
        }
        joins.insert(
            join_id.clone(),
            outs.iter().map(|(edge_id, _)| edge_id.clone()).collect(),
        );
        join_split.insert(join_id, split_id.clone());
        splits.insert(split_id, outs);
    }
    for node in &document.nodes {
        if node.kind == GraphNodeKind::Join && !join_split.contains_key(&node.id) {
            return Err(GraphDebugError::UnsupportedShape(node.id.clone()));
        }
    }
    Ok((splits, joins, join_split))
}

fn validate_debug(
    document: &GraphDocumentView,
    input: &DebugInput,
) -> Result<
    (
        HashMap<String, Vec<(String, String)>>,
        HashMap<String, Vec<String>>,
        HashMap<String, String>,
    ),
    GraphDebugError,
> {
    validate_graph(document).map_err(GraphDebugError::InvalidGraph)?;
    let parallel = check_parallel(document)?;
    DebugLimits::new(input.limits().max_steps, input.limits().max_loop_iterations)?;
    check_choices(document, input)?;
    if !document
        .nodes
        .iter()
        .any(|node| node.kind == GraphNodeKind::Start)
    {
        return Err(GraphDebugError::Stuck(String::new()));
    }
    Ok(parallel)
}

impl GraphDebugState {
    pub fn new(document: GraphDocumentView, input: DebugInput) -> Result<Self, GraphDebugError> {
        let (splits, joins, join_split) = validate_debug(&document, &input)?;
        let start = document
            .nodes
            .iter()
            .find(|node| node.kind == GraphNodeKind::Start)
            .map(|node| node.id.clone())
            .ok_or(GraphDebugError::Stuck(String::new()))?;
        Ok(Self {
            document,
            input,
            current: start,
            via_edge: None,
            visits: HashMap::new(),
            trace: Vec::new(),
            steps: 0,
            breakpoints: BTreeSet::new(),
            paused: false,
            skip_breakpoint: false,
            finished: false,
            stopped: false,
            error: None,
            pending: VecDeque::new(),
            arrivals: HashMap::new(),
            join_edges: HashMap::new(),
            branch: None,
            splits,
            joins,
            join_split,
        })
    }

    pub fn document(&self) -> &GraphDocumentView {
        &self.document
    }

    pub fn input(&self) -> &DebugInput {
        &self.input
    }

    pub fn limits(&self) -> DebugLimits {
        self.input.limits()
    }

    pub fn status(&self) -> DebugStatus {
        if self.finished {
            DebugStatus::Finished
        } else if self.stopped {
            DebugStatus::Stopped
        } else if self.error.is_some() {
            DebugStatus::Failed
        } else if self.paused {
            DebugStatus::Paused
        } else {
            DebugStatus::Running
        }
    }

    pub fn steps(&self) -> u64 {
        self.steps
    }

    pub fn trace(&self) -> &[DebugEvent] {
        &self.trace
    }

    pub fn error(&self) -> Option<&GraphDebugError> {
        self.error.as_ref()
    }

    pub fn current_node(&self) -> Option<&str> {
        if self.finished || self.stopped {
            None
        } else {
            Some(self.current.as_str())
        }
    }

    pub fn failed_node(&self) -> Option<&str> {
        if self.stopped {
            return Some(self.current.as_str());
        }
        match &self.error {
            Some(GraphDebugError::Stuck(node)) if !node.is_empty() => Some(node.as_str()),
            Some(GraphDebugError::BudgetExhausted) => Some(self.current.as_str()),
            _ => None,
        }
    }

    pub fn visits_of(&self, node: &str) -> u32 {
        self.visits.get(node).copied().unwrap_or(0)
    }

    pub fn breakpoints(&self) -> &BTreeSet<String> {
        &self.breakpoints
    }

    pub fn has_breakpoint(&self, node: &str) -> bool {
        self.breakpoints.contains(node)
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    pub fn can_step(&self) -> bool {
        !self.finished
            && !self.stopped
            && !self.paused
            && self.error.is_none()
            && self.steps < self.input.limits().max_steps
    }

    pub fn can_resume(&self) -> bool {
        self.paused
    }

    pub fn can_reset(&self) -> bool {
        self.steps > 0
            || !self.trace.is_empty()
            || self.paused
            || self.finished
            || self.stopped
            || self.error.is_some()
    }

    pub fn set_breakpoint(&mut self, node: &str) -> Result<(), GraphDebugError> {
        if self.document.node(node).is_none() {
            return Err(GraphDebugError::UnknownNode(node.to_owned()));
        }
        self.breakpoints.insert(node.to_owned());
        Ok(())
    }

    pub fn clear_breakpoint(&mut self, node: &str) -> bool {
        self.breakpoints.remove(node)
    }

    pub fn toggle_breakpoint(&mut self, node: &str) -> Result<bool, GraphDebugError> {
        if self.document.node(node).is_none() {
            return Err(GraphDebugError::UnknownNode(node.to_owned()));
        }
        if self.breakpoints.remove(node) {
            Ok(false)
        } else {
            self.breakpoints.insert(node.to_owned());
            Ok(true)
        }
    }

    pub fn resume(&mut self) {
        if self.paused {
            self.paused = false;
            self.skip_breakpoint = true;
        }
    }

    pub fn reset(&mut self) {
        self.current = self
            .document
            .nodes
            .iter()
            .find(|node| node.kind == GraphNodeKind::Start)
            .map(|node| node.id.clone())
            .unwrap_or_default();
        self.via_edge = None;
        self.visits.clear();
        self.trace.clear();
        self.steps = 0;
        self.paused = false;
        self.skip_breakpoint = false;
        self.finished = false;
        self.stopped = false;
        self.pending.clear();
        self.arrivals.clear();
        self.join_edges.clear();
        self.branch = None;
        match validate_debug(&self.document, &self.input) {
            Ok((splits, joins, join_split)) => {
                self.splits = splits;
                self.joins = joins;
                self.join_split = join_split;
                self.error = None;
            }
            Err(error) => {
                self.splits.clear();
                self.joins.clear();
                self.join_split.clear();
                self.error = Some(error);
            }
        }
    }

    pub fn sync(&mut self, document: GraphDocumentView, input: DebugInput) -> bool {
        if document == self.document && input == self.input {
            return false;
        }
        match GraphDebugState::new(document.clone(), input.clone()) {
            Ok(fresh) => {
                let kept: BTreeSet<String> = self
                    .breakpoints
                    .iter()
                    .filter(|id| document.node(id).is_some())
                    .cloned()
                    .collect();
                *self = fresh;
                self.breakpoints = kept;
                true
            }
            Err(error) => {
                let kept: BTreeSet<String> = self
                    .breakpoints
                    .iter()
                    .filter(|id| document.node(id).is_some())
                    .cloned()
                    .collect();
                self.document = document;
                self.input = input;
                self.splits.clear();
                self.joins.clear();
                self.join_split.clear();
                self.reset();
                self.error = Some(error);
                self.breakpoints = kept;
                false
            }
        }
    }

    fn outcome(&self, node: &str, breakpoint: bool, loop_bound: bool) -> DebugOutcome {
        DebugOutcome {
            node: node.to_owned(),
            status: self.status(),
            breakpoint,
            loop_bound,
        }
    }

    fn fail<T>(&mut self, error: GraphDebugError) -> Result<T, GraphDebugError> {
        self.error = Some(error.clone());
        Err(error)
    }

    fn arrive(
        &mut self,
        join: &str,
        branch_key: &str,
        via: &str,
    ) -> Result<Option<Vec<String>>, GraphDebugError> {
        let split = self
            .join_split
            .get(join)
            .cloned()
            .ok_or_else(|| GraphDebugError::UnsupportedShape(join.to_owned()))?;
        let expected = self.joins.get(join).cloned().unwrap_or_default();
        let belongs = self
            .splits
            .get(&split)
            .is_some_and(|outs| outs.iter().any(|(edge_id, _)| edge_id == branch_key));
        if !belongs {
            return Err(GraphDebugError::UnsupportedShape(join.to_owned()));
        }
        let complete = {
            let arrivals = self.arrivals.entry(join.to_owned()).or_default();
            if !arrivals.insert(branch_key.to_owned()) {
                return Err(GraphDebugError::UnsupportedShape(join.to_owned()));
            }
            arrivals.len() == expected.len()
        };
        self.join_edges
            .entry(join.to_owned())
            .or_default()
            .push(via.to_owned());
        if complete {
            self.arrivals.remove(join);
            Ok(Some(self.join_edges.remove(join).unwrap_or_default()))
        } else {
            Ok(None)
        }
    }

    fn take_pending(&mut self) -> bool {
        match self.pending.pop_front() {
            Some((next, via, branch)) => {
                self.current = next;
                self.via_edge = via;
                self.branch = branch;
                true
            }
            None => false,
        }
    }

    pub fn step(&mut self) -> Result<DebugOutcome, GraphDebugError> {
        if self.finished || self.stopped {
            return self.fail(GraphDebugError::Terminated);
        }
        if self.paused {
            self.error = None;
            let node = self.current.clone();
            return Ok(self.outcome(&node, true, false));
        }
        if let Some(error) = self.error.clone() {
            return Err(error);
        }
        if self.breakpoints.contains(&self.current) && !self.skip_breakpoint {
            self.paused = true;
            let node = self.current.clone();
            self.trace
                .push(DebugEvent::BreakpointHit { node: node.clone() });
            self.error = None;
            return Ok(self.outcome(&node, true, false));
        }
        self.skip_breakpoint = false;
        let Some(node_view) = self.document.node(&self.current).cloned() else {
            return self.fail(GraphDebugError::Stuck(self.current.clone()));
        };
        let visit = self.visits_of(&self.current).saturating_add(1);
        if node_view.kind == GraphNodeKind::Loop && visit > self.input.limits().max_loop_iterations
        {
            self.stopped = true;
            let node = self.current.clone();
            self.trace
                .push(DebugEvent::LoopBound { node: node.clone() });
            self.error = None;
            return Ok(self.outcome(&node, false, true));
        }
        if self.steps >= self.input.limits().max_steps {
            return self.fail(GraphDebugError::BudgetExhausted);
        }
        let edges = outgoing(&self.document, &self.current);
        let fork = if node_view.kind == GraphNodeKind::Condition
            || node_view.kind == GraphNodeKind::End
        {
            None
        } else {
            self.splits.get(&self.current).cloned()
        };
        let chosen: Option<(String, String)> = if node_view.kind == GraphNodeKind::End {
            None
        } else if fork.is_some() {
            None
        } else if node_view.kind == GraphNodeKind::Condition {
            let wanted = self
                .input
                .choice_for(&self.current)
                .map(|edge| edge.to_owned());
            let picked = match wanted {
                Some(edge_id) => edges
                    .iter()
                    .find(|edge| edge.id == edge_id && edge.kind == GraphEdgeKind::Next)
                    .map(|edge| (edge.id.clone(), edge.to.clone())),
                None if self.branch.is_some() => None,
                None => edges
                    .iter()
                    .find(|edge| edge.kind == GraphEdgeKind::Next)
                    .map(|edge| (edge.id.clone(), edge.to.clone())),
            };
            match picked {
                Some(pair) => Some(pair),
                None => return self.fail(GraphDebugError::Stuck(self.current.clone())),
            }
        } else {
            match edges
                .iter()
                .find(|edge| edge.kind == GraphEdgeKind::Next)
                .or_else(|| edges.first())
            {
                Some(edge) => Some((edge.id.clone(), edge.to.clone())),
                None => return self.fail(GraphDebugError::Stuck(self.current.clone())),
            }
        };
        self.error = None;
        self.steps += 1;
        self.visits.insert(self.current.clone(), visit);
        self.trace.push(DebugEvent::Executed {
            node: node_view.id.clone(),
            kind: node_view.kind,
            via_edge: self.via_edge.clone(),
            visit,
        });
        if node_view.kind == GraphNodeKind::End {
            if !self.pending.is_empty() {
                return self.fail(GraphDebugError::UnsupportedShape(node_view.id.clone()));
            }
            self.finished = true;
            self.trace.push(DebugEvent::Finished {
                node: node_view.id.clone(),
            });
            return Ok(self.outcome(&node_view.id, false, false));
        }
        if let Some(targets) = fork {
            self.trace.push(DebugEvent::Forked {
                node: node_view.id.clone(),
                edges: targets.iter().map(|(id, _)| id.clone()).collect(),
            });
            let paired_join = self.join_split.get(&node_view.id).cloned();
            let mut tokens: VecDeque<(String, Option<String>, Option<String>)> = VecDeque::new();
            let mut completed: Option<(String, String, Vec<String>)> = None;
            for (edge_id, target) in targets {
                if paired_join.as_deref() == Some(target.as_str()) {
                    match self.arrive(&target, &edge_id, &edge_id) {
                        Ok(Some(edges)) => completed = Some((target, edge_id, edges)),
                        Ok(None) => {}
                        Err(error) => return self.fail(error),
                    }
                } else {
                    tokens.push_back((target, Some(edge_id.clone()), Some(edge_id)));
                }
            }
            if let Some((join_id, via, edges)) = completed {
                if !tokens.is_empty() || !self.pending.is_empty() {
                    return self.fail(GraphDebugError::UnsupportedShape(node_view.id.clone()));
                }
                self.trace.push(DebugEvent::Joined {
                    node: join_id.clone(),
                    edges,
                });
                self.current = join_id;
                self.via_edge = Some(via);
                self.branch = None;
                return Ok(self.outcome(&node_view.id, false, false));
            }
            self.pending.extend(tokens);
            return if self.take_pending() {
                Ok(self.outcome(&node_view.id, false, false))
            } else {
                self.fail(GraphDebugError::Stuck(node_view.id.clone()))
            };
        }
        let Some((edge_id, target)) = chosen else {
            return self.fail(GraphDebugError::Stuck(node_view.id.clone()));
        };
        if node_view.kind == GraphNodeKind::Condition {
            self.trace.push(DebugEvent::BranchChosen {
                node: node_view.id.clone(),
                edge: edge_id.clone(),
                target: target.clone(),
            });
        }
        if self.join_split.contains_key(&target) {
            let Some(branch_key) = self.branch.clone() else {
                return self.fail(GraphDebugError::UnsupportedShape(target));
            };
            return match self.arrive(&target, &branch_key, &edge_id) {
                Ok(Some(edges)) => {
                    self.trace.push(DebugEvent::Joined {
                        node: target.clone(),
                        edges,
                    });
                    self.current = target;
                    self.via_edge = Some(edge_id);
                    self.branch = None;
                    Ok(self.outcome(&node_view.id, false, false))
                }
                Ok(None) => {
                    if self.take_pending() {
                        Ok(self.outcome(&node_view.id, false, false))
                    } else {
                        self.fail(GraphDebugError::Stuck(target))
                    }
                }
                Err(error) => self.fail(error),
            };
        }
        self.current = target;
        self.via_edge = Some(edge_id);
        Ok(self.outcome(&node_view.id, false, false))
    }

    pub fn run(&mut self, max_steps: u64) -> Result<DebugStatus, GraphDebugError> {
        if max_steps == 0 || max_steps > DEBUG_MAX_STEPS {
            return self.fail(GraphDebugError::InvalidLimits);
        }
        let mut done = 0u64;
        while done < max_steps {
            if self.status() != DebugStatus::Running {
                break;
            }
            let outcome = self.step()?;
            if outcome.is_breakpoint() || outcome.is_loop_bound() || outcome.is_finished() {
                break;
            }
            done += 1;
        }
        Ok(self.status())
    }
}

fn emit_snapshot(
    handler: &Option<EventHandler<GraphDebugState>>,
    state: Signal<Option<GraphDebugState>>,
) {
    if let Some(handler) = handler {
        if let Some(current) = state.read().clone() {
            handler.call(current);
        }
    }
}

fn event_line(event: &DebugEvent) -> String {
    match event {
        DebugEvent::Executed {
            node,
            kind,
            via_edge,
            visit,
        } => {
            let via = via_edge
                .as_ref()
                .map(|edge| format!(" via {edge}"))
                .unwrap_or_default();
            let seen = if *visit > 1 {
                format!(" visit {visit}")
            } else {
                String::new()
            };
            format!("{node} ({}){via}{seen}", kind.label())
        }
        DebugEvent::BranchChosen { node, edge, target } => {
            format!("branch {node} -> {target} via {edge}")
        }
        DebugEvent::Forked { node, edges } => {
            format!("fork {node} via {}", edges.join(","))
        }
        DebugEvent::Joined { node, edges } => {
            format!("join {node} via {}", edges.join(","))
        }
        DebugEvent::BreakpointHit { node } => format!("breakpoint {node}"),
        DebugEvent::LoopBound { node } => format!("loop bound {node}"),
        DebugEvent::Finished { node } => format!("finished {node}"),
    }
}

fn trace_projection(trace: &[DebugEvent]) -> Vec<String> {
    trace.iter().map(event_line).collect()
}

#[component]
pub fn GraphDebugger(
    document: GraphDocumentView,
    input: DebugInput,
    on_snapshot: Option<EventHandler<GraphDebugState>>,
) -> Element {
    let mut state = use_signal(|| GraphDebugState::new(document.clone(), input.clone()).ok());
    let mut seen = use_signal(|| (document.clone(), input.clone()));
    let props_changed = {
        let prev = seen.peek();
        prev.0 != document || prev.1 != input
    };
    if props_changed {
        seen.set((document.clone(), input.clone()));
        let mut guard = state.write();
        let unchanged = guard.as_ref().is_some_and(|current| {
            current.document() == &document && current.input() == &input
        });
        if !unchanged {
            let synced = guard
                .as_mut()
                .is_some_and(|current| current.sync(document.clone(), input.clone()));
            if !synced {
                *guard = GraphDebugState::new(document.clone(), input.clone()).ok();
            }
        }
    }
    let snapshot = state.read().clone();
    if let Some(current) = snapshot.as_ref() {
        let status = current.status().label().to_owned();
        let steps = current.steps();
        let max_steps = current.limits().max_steps;
        let current_node = current.current_node().unwrap_or("none").to_owned();
        let shown_error = current.error().map(graph_debug_error_copy);
        let failed_node = current.failed_node().map(|node| node.to_owned());
        let can_step = current.can_step();
        let can_resume = current.can_resume();
        let can_reset = current.can_reset();
        let trace = trace_projection(current.trace());
        let breakpoints = current.breakpoints().clone();
        let visits: HashMap<String, u32> = current
            .document()
            .nodes
            .iter()
            .map(|node| (node.id.clone(), current.visits_of(&node.id)))
            .collect();
        let mut nodes = current.document().nodes.clone();
        nodes.sort_by(|left, right| (left.order, &left.id).cmp(&(right.order, &right.id)));
        let step_emit = on_snapshot.clone();
        let run_emit = on_snapshot.clone();
        let resume_emit = on_snapshot.clone();
        let reset_emit = on_snapshot.clone();
        let toggle_emits: Vec<Option<EventHandler<GraphDebugState>>> =
            nodes.iter().map(|_| on_snapshot.clone()).collect();
        rsx! {
            div {
                class: "graph-debugger",
                role: "region",
                aria_label: "Graph simulation debugger",
                div { class: "graph-debugger-bar",
                    span { class: "fx-muted", "Simulation debugger" }
                    span { class: "fx-muted", "Status: {status}" }
                    span { class: "fx-muted", "Step {steps} of {max_steps}" }
                    span { class: "fx-muted", "Current: {current_node}" }
                    if let Some(failed) = failed_node.as_ref() {
                        span { class: "fx-error", "Failed: {failed}" }
                    }
                }
                p {
                    class: "fx-muted",
                    role: "status",
                    "Synthetic simulation only: steps run locally on the projected copy. Nothing is executed, delivered, or stored."
                }
                if let Some(message) = shown_error.as_ref() {
                    p { class: "fx-error", role: "alert", "{message}" }
                }
                div { class: "graph-debugger-actions",
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        disabled: !can_step,
                        onclick: move |_| {
                            if let Some(current) = state.write().as_mut() {
                                let _ = current.step();
                            }
                            emit_snapshot(&step_emit, state);
                        },
                        "Step"
                    }
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        disabled: !can_step,
                        onclick: move |_| {
                            if let Some(current) = state.write().as_mut() {
                                let limit = current.limits().max_steps;
                                let _ = current.run(limit);
                            }
                            emit_snapshot(&run_emit, state);
                        },
                        "Continue"
                    }
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        disabled: !can_resume,
                        onclick: move |_| {
                            if let Some(current) = state.write().as_mut() {
                                current.resume();
                            }
                            emit_snapshot(&resume_emit, state);
                        },
                        "Resume"
                    }
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        disabled: !can_reset,
                        onclick: move |_| {
                            if let Some(current) = state.write().as_mut() {
                                current.reset();
                            }
                            emit_snapshot(&reset_emit, state);
                        },
                        "Reset"
                    }
                }
                div { class: "graph-debugger-nodes", role: "region", aria_label: "Debugger nodes",
                    p { class: "fx-muted", "Nodes" }
                    ul {
                        for (index, node) in nodes.iter().enumerate() {
                            {
                                let id = node.id.clone();
                                let kind = node.kind.label();
                                let pressed = if breakpoints.contains(&id) {
                                    "true"
                                } else {
                                    "false"
                                };
                                let visit = visits.get(&id).copied().unwrap_or(0);
                                let marker = if failed_node.as_deref() == Some(id.as_str()) {
                                    "failed"
                                } else if current_node == id {
                                    "current"
                                } else if visit > 0 {
                                    "visited"
                                } else {
                                    "pending"
                                };
                                let toggle_emit = toggle_emits[index].clone();
                                let toggle_id = id.clone();
                                rsx! {
                                    li {
                                        key: "debug-node-{id}",
                                        span { "{id} ({kind}) {marker}" }
                                        button {
                                            class: "fx-btn fx-btn-ghost",
                                            r#type: "button",
                                            aria_pressed: "{pressed}",
                                            aria_label: "Toggle breakpoint at {id}",
                                            onclick: move |_| {
                                                if let Some(current) = state.write().as_mut() {
                                                    let _ = current.toggle_breakpoint(&toggle_id);
                                                }
                                                emit_snapshot(&toggle_emit, state);
                                            },
                                            "Breakpoint {id}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "graph-debugger-trace", role: "region", aria_label: "Simulation trace",
                    p { class: "fx-muted", "Trace" }
                    if trace.is_empty() {
                        p { class: "fx-muted", "No steps yet" }
                    }
                    ol {
                        for (index, line) in trace.iter().enumerate() {
                            li {
                                key: "debug-step-{index}",
                                "{line}"
                            }
                        }
                    }
                }
            }
        }
    } else {
        rsx! {
            div {
                class: "graph-debugger",
                role: "region",
                aria_label: "Graph simulation debugger",
                p { class: "fx-muted", "Simulation debugger" }
                p {
                    class: "fx-muted",
                    role: "status",
                    "Synthetic simulation only: steps run locally on the projected copy. Nothing is executed, delivered, or stored."
                }
                p { class: "fx-error", role: "alert", "The projected graph or simulation input is invalid." }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_editor::render_harness::{held, Live};
    use crate::graph_editor::GraphNodeView;

    fn n(id: &str, kind: GraphNodeKind, order: u32) -> GraphNodeView {
        GraphNodeView::new(id, kind, order, 100 + order * 100, 500)
    }

    fn e(id: &str, from: &str, to: &str) -> GraphEdgeView {
        GraphEdgeView::new(id, from, to, GraphEdgeKind::Next)
    }

    fn chain() -> GraphDocumentView {
        GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                n("a", GraphNodeKind::Task, 1),
                n("b", GraphNodeKind::Task, 2),
                n("e", GraphNodeKind::End, 3),
            ],
            vec![e("e1", "s", "a"), e("e2", "a", "b"), e("e3", "b", "e")],
        )
    }

    fn branched() -> GraphDocumentView {
        let mut gate = n("c", GraphNodeKind::Condition, 1);
        gate.config = Some("{\"conditionId\":\"route-1\"}".to_owned());
        GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                gate,
                n("a", GraphNodeKind::Task, 2),
                n("b", GraphNodeKind::Task, 3),
                n("e", GraphNodeKind::End, 4),
            ],
            vec![
                e("e1", "s", "c"),
                e("e2", "c", "a"),
                e("e3", "c", "b"),
                e("e4", "a", "e"),
                e("e5", "b", "e"),
            ],
        )
    }

    fn forked() -> GraphDocumentView {
        let mut fork = n("f", GraphNodeKind::Split, 1);
        fork.config = Some("{\"join\":\"j\"}".to_owned());
        GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                fork,
                n("a1", GraphNodeKind::Task, 2),
                n("a2", GraphNodeKind::Task, 3),
                n("b1", GraphNodeKind::Task, 4),
                n("j", GraphNodeKind::Join, 5),
                n("e", GraphNodeKind::End, 6),
            ],
            vec![
                e("e1", "s", "f"),
                e("e2", "f", "a1"),
                e("e3", "f", "b1"),
                e("e4", "a1", "a2"),
                e("e5", "a2", "j"),
                e("e6", "b1", "j"),
                e("e7", "j", "e"),
            ],
        )
    }

    fn nested_fork() -> GraphDocumentView {
        let mut fork = n("f", GraphNodeKind::Split, 1);
        fork.config = Some("{\"join\":\"j\"}".to_owned());
        let mut inner = n("a", GraphNodeKind::Split, 2);
        inner.config = Some("{\"join\":\"j2\"}".to_owned());
        GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                fork,
                inner,
                n("b", GraphNodeKind::Task, 3),
                n("a1", GraphNodeKind::Task, 4),
                n("a2", GraphNodeKind::Task, 5),
                n("j2", GraphNodeKind::Join, 6),
                n("j", GraphNodeKind::Join, 7),
                n("e", GraphNodeKind::End, 8),
            ],
            vec![
                e("e1", "s", "f"),
                e("e2", "f", "a"),
                e("e3", "f", "b"),
                e("e4", "a", "a1"),
                e("e5", "a", "a2"),
                e("e6", "a1", "j2"),
                e("e7", "a2", "j2"),
                e("e8", "j2", "j"),
                e("e9", "b", "j"),
                e("e10", "j", "e"),
            ],
        )
    }

    fn branch_condition() -> GraphDocumentView {
        let mut fork = n("sp", GraphNodeKind::Split, 1);
        fork.config = Some("{\"join\":\"j\"}".to_owned());
        let mut gate = n("c", GraphNodeKind::Condition, 2);
        gate.config = Some("{\"conditionId\":\"route-1\"}".to_owned());
        GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                fork,
                gate,
                n("a1", GraphNodeKind::Task, 3),
                n("a2", GraphNodeKind::Task, 4),
                n("b", GraphNodeKind::Task, 5),
                n("j", GraphNodeKind::Join, 6),
                n("e", GraphNodeKind::End, 7),
            ],
            vec![
                e("e1", "s", "sp"),
                e("e2", "sp", "c"),
                e("e3", "sp", "b"),
                e("e4", "c", "a1"),
                e("e5", "c", "a2"),
                e("e6", "a1", "j"),
                e("e7", "a2", "j"),
                e("e8", "b", "j"),
                e("e9", "j", "e"),
            ],
        )
    }

    fn looped() -> GraphDocumentView {
        let mut gate = n("c", GraphNodeKind::Condition, 2);
        gate.config = Some("{\"conditionId\":\"again\"}".to_owned());
        let mut iteration = n("l", GraphNodeKind::Loop, 1);
        iteration.config = Some("{\"maxIterations\":3}".to_owned());
        GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                iteration,
                gate,
                n("t", GraphNodeKind::Task, 3),
                n("e", GraphNodeKind::End, 4),
            ],
            vec![
                e("e1", "s", "l"),
                e("e2", "l", "c"),
                e("e3", "c", "t"),
                e("e4", "c", "e"),
                GraphEdgeView::new("e5", "t", "l", GraphEdgeKind::Back),
            ],
        )
    }

    fn limits(steps: u64, loops: u32) -> DebugLimits {
        DebugLimits::new(steps, loops).unwrap()
    }

    fn debug(document: GraphDocumentView, input: DebugInput) -> GraphDebugState {
        GraphDebugState::new(document, input).unwrap()
    }

    fn executed(state: &GraphDebugState) -> Vec<String> {
        state
            .trace()
            .iter()
            .filter_map(|event| match event {
                DebugEvent::Executed { node, .. } => Some(node.clone()),
                _ => None,
            })
            .collect()
    }

    fn count(state: &GraphDebugState, label: &str) -> usize {
        state
            .trace()
            .iter()
            .filter(|event| match event {
                DebugEvent::BreakpointHit { .. } => label == "breakpoint",
                DebugEvent::LoopBound { .. } => label == "loop",
                DebugEvent::BranchChosen { .. } => label == "branch",
                DebugEvent::Forked { .. } => label == "fork",
                DebugEvent::Joined { .. } => label == "join",
                DebugEvent::Finished { .. } => label == "finished",
                DebugEvent::Executed { .. } => label == "executed",
            })
            .count()
    }

    #[test]
    fn step_walks_the_chain_one_node_at_a_time() {
        let mut state = debug(chain(), DebugInput::default());
        assert_eq!(state.current_node(), Some("s"));
        assert_eq!(state.status(), DebugStatus::Running);
        let first = state.step().unwrap();
        assert_eq!(first.node(), "s");
        assert_eq!(state.current_node(), Some("a"));
        assert_eq!(state.step().unwrap().node(), "a");
        assert_eq!(state.step().unwrap().node(), "b");
        let last = state.step().unwrap();
        assert_eq!(last.node(), "e");
        assert!(last.is_finished());
        assert_eq!(state.status(), DebugStatus::Finished);
        assert_eq!(state.current_node(), None);
        assert_eq!(executed(&state), ["s", "a", "b", "e"]);
        assert_eq!(state.steps(), 4);
        assert_eq!(count(&state, "finished"), 1);
        assert_eq!(
            state.trace()[1],
            DebugEvent::Executed {
                node: "a".to_owned(),
                kind: GraphNodeKind::Task,
                via_edge: Some("e1".to_owned()),
                visit: 1,
            }
        );
    }

    #[test]
    fn finished_debugger_rejects_further_steps_without_changing_state() {
        let mut state = debug(chain(), DebugInput::default());
        assert_eq!(state.run(10).unwrap(), DebugStatus::Finished);
        let trace = state.trace().to_vec();
        assert_eq!(state.step(), Err(GraphDebugError::Terminated));
        assert_eq!(state.trace(), trace.as_slice());
        assert_eq!(state.steps(), 4);
        assert!(!state.can_step());
    }

    #[test]
    fn breakpoint_pauses_before_the_node_and_resume_executes_it() {
        let mut state = debug(chain(), DebugInput::default());
        state.set_breakpoint("a").unwrap();
        state.step().unwrap();
        let hit = state.step().unwrap();
        assert!(hit.is_breakpoint());
        assert_eq!(hit.node(), "a");
        assert_eq!(hit.status(), DebugStatus::Paused);
        assert_eq!(state.steps(), 1);
        assert_eq!(state.current_node(), Some("a"));
        let again = state.step().unwrap();
        assert!(again.is_breakpoint());
        assert_eq!(state.steps(), 1);
        assert_eq!(count(&state, "breakpoint"), 1);
        assert!(!state.can_step());
        assert!(state.can_resume());
        state.resume();
        assert!(state.can_step());
        assert_eq!(state.run(10).unwrap(), DebugStatus::Finished);
        assert_eq!(count(&state, "breakpoint"), 1);
        assert_eq!(executed(&state), ["s", "a", "b", "e"]);
    }

    #[test]
    fn breakpoint_on_a_loop_node_pauses_on_every_visit() {
        let input = DebugInput::with_limits(limits(100, 2)).unwrap();
        let mut state = debug(looped(), input);
        state.set_breakpoint("l").unwrap();
        state.step().unwrap();
        let first = state.step().unwrap();
        assert!(first.is_breakpoint());
        assert_eq!(first.node(), "l");
        assert_eq!(state.steps(), 1);
        state.resume();
        state.step().unwrap();
        state.step().unwrap();
        state.step().unwrap();
        let second = state.step().unwrap();
        assert!(second.is_breakpoint());
        assert_eq!(second.node(), "l");
        assert_eq!(count(&state, "breakpoint"), 2);
        assert_eq!(state.visits_of("l"), 1);
    }

    #[test]
    fn cleared_breakpoint_never_pauses_and_unknown_nodes_are_rejected() {
        let mut state = debug(chain(), DebugInput::default());
        state.set_breakpoint("a").unwrap();
        assert!(state.clear_breakpoint("a"));
        assert!(!state.has_breakpoint("a"));
        assert_eq!(state.run(10).unwrap(), DebugStatus::Finished);
        assert_eq!(count(&state, "breakpoint"), 0);
        let mut fresh = debug(chain(), DebugInput::default());
        assert_eq!(
            fresh.set_breakpoint("ghost"),
            Err(GraphDebugError::UnknownNode("ghost".to_owned()))
        );
        assert_eq!(
            fresh.toggle_breakpoint("ghost"),
            Err(GraphDebugError::UnknownNode("ghost".to_owned()))
        );
        assert!(fresh.toggle_breakpoint("a").unwrap());
        assert!(!fresh.toggle_breakpoint("a").unwrap());
    }

    #[test]
    fn condition_defaults_to_the_first_sorted_edge() {
        let mut state = debug(branched(), DebugInput::default());
        assert_eq!(state.run(10).unwrap(), DebugStatus::Finished);
        assert_eq!(executed(&state), ["s", "c", "a", "e"]);
        assert_eq!(count(&state, "branch"), 1);
        assert!(state.trace().contains(&DebugEvent::BranchChosen {
            node: "c".to_owned(),
            edge: "e2".to_owned(),
            target: "a".to_owned(),
        }));
    }

    #[test]
    fn projected_choice_selects_the_named_edge_deterministically() {
        let input = DebugInput::new(
            vec![("c".to_owned(), "e3".to_owned())],
            DebugLimits::default(),
        )
        .unwrap();
        let mut state = debug(branched(), input);
        assert_eq!(state.run(10).unwrap(), DebugStatus::Finished);
        assert_eq!(executed(&state), ["s", "c", "b", "e"]);
    }

    #[test]
    fn fork_traverses_both_branches_and_waits_at_the_join_barrier() {
        let mut state = debug(forked(), DebugInput::default());
        assert_eq!(state.step().unwrap().node(), "s");
        assert_eq!(state.step().unwrap().node(), "f");
        assert_eq!(state.current_node(), Some("a1"));
        assert_eq!(state.step().unwrap().node(), "a1");
        assert_eq!(state.step().unwrap().node(), "a2");
        assert_eq!(state.current_node(), Some("b1"));
        assert_eq!(state.visits_of("j"), 0);
        assert_eq!(count(&state, "join"), 0);
        assert_eq!(state.step().unwrap().node(), "b1");
        assert_eq!(state.current_node(), Some("j"));
        assert_eq!(count(&state, "join"), 1);
        assert_eq!(state.run(10).unwrap(), DebugStatus::Finished);
        assert_eq!(executed(&state), ["s", "f", "a1", "a2", "b1", "j", "e"]);
        assert_eq!(state.visits_of("j"), 1);
        assert_eq!(state.visits_of("a1"), 1);
        assert_eq!(state.visits_of("b1"), 1);
        assert_eq!(count(&state, "fork"), 1);
        assert_eq!(count(&state, "branch"), 0);
        assert!(state.trace().contains(&DebugEvent::Forked {
            node: "f".to_owned(),
            edges: vec!["e2".to_owned(), "e3".to_owned()],
        }));
        assert!(state.trace().contains(&DebugEvent::Joined {
            node: "j".to_owned(),
            edges: vec!["e5".to_owned(), "e6".to_owned()],
        }));
        let lines = trace_projection(state.trace());
        assert!(lines.iter().any(|line| line == "fork f via e2,e3"), "{lines:?}");
        assert!(lines.iter().any(|line| line == "join j via e5,e6"), "{lines:?}");
    }

    #[test]
    fn nested_fork_shape_is_rejected_at_construction() {
        assert_eq!(
            GraphDebugState::new(nested_fork(), DebugInput::default()),
            Err(GraphDebugError::InvalidGraph(
                GraphValidationError::PortMismatch("f".to_owned())
            ))
        );
    }

    #[test]
    fn condition_in_fork_branch_requires_a_projected_choice() {
        let mut unchosen = debug(branch_condition(), DebugInput::default());
        assert_eq!(
            unchosen.run(100),
            Err(GraphDebugError::Stuck("c".to_owned()))
        );
        assert!(!unchosen.is_finished());
        assert_eq!(unchosen.visits_of("j"), 0);
        assert_eq!(count(&unchosen, "join"), 0);
        assert_eq!(executed(&unchosen), ["s", "sp"]);
        let input = DebugInput::new(
            vec![("c".to_owned(), "e5".to_owned())],
            DebugLimits::default(),
        )
        .unwrap();
        let mut state = debug(branch_condition(), input);
        assert_eq!(state.run(100).unwrap(), DebugStatus::Finished);
        assert_eq!(
            executed(&state),
            ["s", "sp", "c", "a2", "b", "j", "e"]
        );
        assert_eq!(state.visits_of("a1"), 0);
        assert_eq!(state.visits_of("j"), 1);
        assert_eq!(count(&state, "branch"), 1);
        assert!(state.trace().contains(&DebugEvent::Forked {
            node: "sp".to_owned(),
            edges: vec!["e2".to_owned(), "e3".to_owned()],
        }));
        assert!(state.trace().contains(&DebugEvent::Joined {
            node: "j".to_owned(),
            edges: vec!["e7".to_owned(), "e8".to_owned()],
        }));
    }

    #[test]
    fn canonical_split_join_config_is_enforced_at_construction() {
        let mut ghost = forked();
        for node in &mut ghost.nodes {
            if node.id == "f" {
                node.config = Some("{\"join\":\"ghost\"}".to_owned());
            }
        }
        assert_eq!(
            GraphDebugState::new(ghost, DebugInput::default()),
            Err(GraphDebugError::InvalidGraph(
                GraphValidationError::InvalidConfig("f".to_owned())
            ))
        );
        let orphan = GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                n("a", GraphNodeKind::Task, 1),
                n("j", GraphNodeKind::Join, 2),
                n("e", GraphNodeKind::End, 3),
            ],
            vec![e("e1", "s", "a"), e("e2", "a", "j"), e("e3", "j", "e")],
        );
        assert_eq!(
            GraphDebugState::new(orphan, DebugInput::default()),
            Err(GraphDebugError::InvalidGraph(
                GraphValidationError::InvalidConfig("j".to_owned())
            ))
        );
        let legacy = GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                n("f", GraphNodeKind::Task, 1),
                n("a1", GraphNodeKind::Task, 2),
                n("a2", GraphNodeKind::Task, 3),
                n("b1", GraphNodeKind::Task, 4),
                n("j", GraphNodeKind::Task, 5),
                n("e", GraphNodeKind::End, 6),
            ],
            vec![
                e("e1", "s", "f"),
                e("e2", "f", "a1"),
                e("e3", "f", "b1"),
                e("e4", "a1", "a2"),
                e("e5", "a2", "j"),
                e("e6", "b1", "j"),
                e("e7", "j", "e"),
            ],
        );
        assert_eq!(
            GraphDebugState::new(legacy, DebugInput::default()),
            Err(GraphDebugError::InvalidGraph(
                GraphValidationError::PortMismatch("f".to_owned())
            ))
        );
    }

    #[test]
    fn invalid_projected_choices_are_rejected_before_stepping() {
        for choices in [
            vec![("c".to_owned(), "e1".to_owned())],
            vec![("c".to_owned(), "ghost".to_owned())],
            vec![("ghost".to_owned(), "e2".to_owned())],
            vec![("a".to_owned(), "e4".to_owned())],
            vec![
                ("c".to_owned(), "e2".to_owned()),
                ("c".to_owned(), "e3".to_owned()),
            ],
        ] {
            let input = DebugInput::new(choices.clone(), DebugLimits::default());
            let rejected = match &input {
                Ok(valid) => GraphDebugState::new(branched(), valid.clone()).is_err(),
                Err(_) => true,
            };
            assert!(rejected, "{choices:?}");
        }
        let input = DebugInput::new(
            vec![("c".to_owned(), "e1".to_owned())],
            DebugLimits::default(),
        )
        .unwrap();
        assert_eq!(
            GraphDebugState::new(branched(), input),
            Err(GraphDebugError::InvalidChoice("c".to_owned()))
        );
    }

    #[test]
    fn loop_bound_stops_deterministically_without_finishing() {
        let input = DebugInput::with_limits(limits(100, 2)).unwrap();
        let mut state = debug(looped(), input);
        assert_eq!(state.run(100).unwrap(), DebugStatus::Stopped);
        assert!(state.is_stopped());
        assert_eq!(state.current_node(), None);
        assert_eq!(state.visits_of("l"), 2);
        assert_eq!(count(&state, "loop"), 1);
        assert_eq!(count(&state, "finished"), 0);
        assert_eq!(executed(&state), ["s", "l", "c", "t", "l", "c", "t"]);
        assert_eq!(state.step(), Err(GraphDebugError::Terminated));
    }

    #[test]
    fn loop_exit_choice_finishes_within_the_bound() {
        let input = DebugInput::new(
            vec![("c".to_owned(), "e4".to_owned())],
            DebugLimits::default(),
        )
        .unwrap();
        let mut state = debug(looped(), input);
        assert_eq!(state.run(100).unwrap(), DebugStatus::Finished);
        assert_eq!(executed(&state), ["s", "l", "c", "e"]);
    }

    #[test]
    fn step_budget_exhaustion_fails_without_advancing() {
        let input = DebugInput::with_limits(limits(2, 8)).unwrap();
        let mut state = debug(chain(), input);
        assert_eq!(state.run(10), Err(GraphDebugError::BudgetExhausted));
        assert_eq!(state.steps(), 2);
        assert_eq!(state.current_node(), Some("b"));
        assert_eq!(executed(&state), ["s", "a"]);
        assert_eq!(state.step(), Err(GraphDebugError::BudgetExhausted));
        assert_eq!(state.steps(), 2);
        assert_eq!(state.current_node(), Some("b"));
    }

    #[test]
    fn step_controls_disable_at_the_budget_and_reset_reenables_them() {
        let input = DebugInput::with_limits(limits(2, 8)).unwrap();
        let mut state = debug(chain(), input);
        assert!(state.can_step());
        state.step().unwrap();
        assert!(state.can_step());
        state.step().unwrap();
        assert_eq!(state.steps(), 2);
        assert!(!state.can_step());
        assert!(state.can_reset());
        assert_eq!(state.step(), Err(GraphDebugError::BudgetExhausted));
        state.reset();
        assert!(state.can_step());
        assert_eq!(state.step().unwrap().node(), "s");
    }

    #[test]
    fn invalid_limits_and_run_counts_are_rejected() {
        assert_eq!(DebugLimits::new(0, 1), Err(GraphDebugError::InvalidLimits));
        assert_eq!(
            DebugLimits::new(DEBUG_MAX_STEPS + 1, 1),
            Err(GraphDebugError::InvalidLimits)
        );
        assert_eq!(DebugLimits::new(1, 0), Err(GraphDebugError::InvalidLimits));
        assert_eq!(
            DebugLimits::new(1, DEBUG_MAX_LOOP_ITERATIONS + 1),
            Err(GraphDebugError::InvalidLimits)
        );
        assert!(DebugLimits::new(1, 1).is_ok());
        let mut state = debug(chain(), DebugInput::default());
        assert_eq!(state.run(0), Err(GraphDebugError::InvalidLimits));
        assert_eq!(
            state.run(DEBUG_MAX_STEPS + 1),
            Err(GraphDebugError::InvalidLimits)
        );
        assert_eq!(state.steps(), 0);
        assert_eq!(state.current_node(), Some("s"));
    }

    #[test]
    fn invalid_graph_is_rejected_at_construction() {
        let mut invalid = chain();
        invalid.nodes.retain(|node| node.id != "e");
        assert_eq!(
            GraphDebugState::new(invalid, DebugInput::default()),
            Err(GraphDebugError::InvalidGraph(
                GraphValidationError::MissingEnd
            ))
        );
    }

    #[test]
    fn same_inputs_produce_identical_traces_and_leave_inputs_unchanged() {
        let document = looped();
        let input = DebugInput::new(
            vec![("c".to_owned(), "e4".to_owned())],
            DebugLimits::default(),
        )
        .unwrap();
        let mut first = debug(document.clone(), input.clone());
        let mut second = debug(document.clone(), input.clone());
        first.run(100).unwrap();
        second.run(100).unwrap();
        assert_eq!(first.trace(), second.trace());
        assert_eq!(first.steps(), second.steps());
        assert_eq!(first.document(), &document);
        assert_eq!(first.input(), &input);
        assert_eq!(document, looped());
    }

    #[test]
    fn reset_restarts_at_the_start_and_keeps_breakpoints() {
        let mut state = debug(chain(), DebugInput::default());
        state.set_breakpoint("a").unwrap();
        assert_eq!(state.run(10).unwrap(), DebugStatus::Paused);
        state.reset();
        assert_eq!(state.status(), DebugStatus::Running);
        assert_eq!(state.steps(), 0);
        assert!(state.trace().is_empty());
        assert_eq!(state.current_node(), Some("s"));
        assert!(state.has_breakpoint("a"));
        assert_eq!(state.step().unwrap().node(), "s");
        assert!(state.step().unwrap().is_breakpoint());
    }

    #[test]
    fn sync_replaces_the_run_and_prunes_stale_breakpoints() {
        let mut state = debug(chain(), DebugInput::default());
        state.set_breakpoint("a").unwrap();
        state.set_breakpoint("b").unwrap();
        state.set_breakpoint("e").unwrap();
        state.step().unwrap();
        assert!(!state.sync(chain(), DebugInput::default()));
        assert_eq!(state.steps(), 1);
        assert!(state.sync(looped(), DebugInput::default()));
        assert_eq!(state.steps(), 0);
        assert_eq!(state.current_node(), Some("s"));
        assert!(!state.has_breakpoint("a"));
        assert!(!state.has_breakpoint("b"));
        assert!(state.has_breakpoint("e"));
        assert_eq!(state.document(), &looped());
    }

    #[test]
    fn sync_to_an_invalid_projection_clears_the_stale_simulated_run() {
        let mut state = debug(chain(), DebugInput::default());
        state.set_breakpoint("a").unwrap();
        state.set_breakpoint("b").unwrap();
        state.set_breakpoint("e").unwrap();
        state.step().unwrap();
        state.step().unwrap();
        assert_eq!(state.steps(), 1);
        assert!(!state.trace().is_empty());
        let mut invalid = chain();
        invalid.nodes.retain(|node| node.id != "e");
        assert!(!state.sync(invalid, DebugInput::default()));
        assert_eq!(state.steps(), 0);
        assert!(state.trace().is_empty());
        assert_eq!(state.visits_of("s"), 0);
        assert_eq!(state.visits_of("a"), 0);
        assert_eq!(state.current_node(), Some("s"));
        assert!(!state.is_finished());
        assert!(!state.is_stopped());
        assert!(!state.is_paused());
        assert_eq!(
            state.error(),
            Some(&GraphDebugError::InvalidGraph(
                GraphValidationError::MissingEnd
            ))
        );
        assert!(state.has_breakpoint("a"));
        assert!(state.has_breakpoint("b"));
        assert!(!state.has_breakpoint("e"));
    }

    #[test]
    fn failed_execution_stops_single_step_until_reset() {
        let mut state = debug(branch_condition(), DebugInput::default());
        assert_eq!(state.run(100), Err(GraphDebugError::Stuck("c".to_owned())));
        let trace = state.trace().to_vec();
        assert_eq!(state.status(), DebugStatus::Failed);
        assert!(!state.can_step());
        assert!(state.can_reset());
        assert_eq!(state.step(), Err(GraphDebugError::Stuck("c".to_owned())));
        assert_eq!(state.trace(), trace.as_slice());
        assert_eq!(state.steps(), 2);
        state.reset();
        assert!(state.can_step());
        assert_eq!(state.step().unwrap().node(), "s");
    }

    #[test]
    fn sync_to_an_invalid_projection_cannot_step_the_stale_run() {
        let mut state = debug(chain(), DebugInput::default());
        state.step().unwrap();
        let mut invalid = chain();
        invalid.nodes.retain(|node| node.id != "e");
        assert!(!state.sync(invalid, DebugInput::default()));
        assert!(!state.can_step());
        assert!(state.can_reset());
        assert_eq!(
            state.step(),
            Err(GraphDebugError::InvalidGraph(
                GraphValidationError::MissingEnd
            ))
        );
        assert_eq!(state.steps(), 0);
        assert!(state.trace().is_empty());
    }

    #[test]
    fn reset_does_not_resurrect_an_invalid_synced_document() {
        let mut state = debug(chain(), DebugInput::default());
        state.step().unwrap();
        let mut invalid = chain();
        invalid.nodes.retain(|node| node.id != "e");
        assert!(!state.sync(invalid, DebugInput::default()));
        state.reset();
        assert!(!state.can_step());
        assert_eq!(state.status(), DebugStatus::Failed);
        assert_eq!(
            state.error(),
            Some(&GraphDebugError::InvalidGraph(
                GraphValidationError::MissingEnd
            ))
        );
        assert_eq!(
            state.step(),
            Err(GraphDebugError::InvalidGraph(
                GraphValidationError::MissingEnd
            ))
        );
        assert_eq!(state.steps(), 0);
        assert!(state.trace().is_empty());
    }

    #[test]
    fn sync_to_an_invalid_revision_drops_prior_sensitive_values_and_step_state() {
        let mut prior = branched();
        for node in &mut prior.nodes {
            node.label = Some("hidden-prior-label".to_owned());
        }
        for node in prior
            .nodes
            .iter_mut()
            .filter(|node| node.kind == GraphNodeKind::Task)
        {
            node.config = Some("{\"tokenField\":\"hidden-prior-token\"}".to_owned());
        }
        let prior_input = DebugInput::new(
            vec![("c".to_owned(), "e3".to_owned())],
            DebugLimits::default(),
        )
        .unwrap();
        let mut state = debug(prior, prior_input);
        state.step().unwrap();
        state.step().unwrap();
        assert_eq!(state.steps(), 2);
        state.set_breakpoint("a").unwrap();
        state.set_breakpoint("c").unwrap();
        let mut invalid = chain();
        invalid.nodes.retain(|node| node.id != "e");
        assert!(!state.sync(invalid.clone(), DebugInput::default()));
        assert_eq!(state.document(), &invalid);
        assert_eq!(state.input(), &DebugInput::default());
        assert_eq!(state.steps(), 0);
        assert!(state.trace().is_empty());
        assert_eq!(state.visits_of("s"), 0);
        assert_eq!(state.visits_of("c"), 0);
        assert_eq!(state.current_node(), Some("s"));
        assert!(state.has_breakpoint("a"));
        assert!(!state.has_breakpoint("c"));
        assert!(state.splits.is_empty());
        assert!(state.joins.is_empty());
        assert!(state.join_split.is_empty());
        let retained = format!("{:?}", state);
        assert!(!retained.contains("hidden-prior-label"), "{retained}");
        assert!(!retained.contains("hidden-prior-token"), "{retained}");
        assert!(!retained.contains("tokenField"), "{retained}");
        let mut no_start = chain();
        no_start.nodes.retain(|node| node.id != "s");
        assert!(state.sync(chain(), DebugInput::default()));
        state.step().unwrap();
        assert!(!state.sync(no_start.clone(), DebugInput::default()));
        assert_eq!(state.document(), &no_start);
        assert_eq!(state.steps(), 0);
        assert!(state.trace().is_empty());
        assert_eq!(state.visits_of("s"), 0);
    }

    #[test]
    fn run_stops_at_the_requested_count_and_at_breakpoints() {
        let mut state = debug(chain(), DebugInput::default());
        assert_eq!(state.run(2).unwrap(), DebugStatus::Running);
        assert_eq!(state.steps(), 2);
        assert_eq!(state.current_node(), Some("b"));
        let mut paused = debug(chain(), DebugInput::default());
        paused.set_breakpoint("b").unwrap();
        assert_eq!(paused.run(10).unwrap(), DebugStatus::Paused);
        assert_eq!(paused.steps(), 2);
        assert_eq!(paused.current_node(), Some("b"));
    }

    #[derive(Clone, PartialEq)]
    struct DebugPayload {
        document: GraphDocumentView,
        input: DebugInput,
    }

    type Held = std::rc::Rc<std::cell::RefCell<Option<Signal<DebugPayload>>>>;

    #[derive(Clone, PartialEq, Props)]
    struct DebugRootProps {
        held_slot: Held,
        initial: DebugPayload,
    }

    fn debug_root(props: DebugRootProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held_slot.borrow_mut() = Some(current);
        let payload = current.read().clone();
        rsx! {
            GraphDebugger {
                document: payload.document,
                input: payload.input,
                on_snapshot: None,
            }
        }
    }

    fn live_debug(document: GraphDocumentView, input: DebugInput) -> Live<DebugPayload> {
        let held = held();
        Live::start(
            debug_root,
            DebugRootProps {
                held_slot: held.clone(),
                initial: DebugPayload { document, input },
            },
            held,
        )
    }

    #[test]
    fn debugger_mount_renders_controls_without_any_effect_actions() {
        let live = live_debug(chain(), DebugInput::default());
        let text = live.text();
        assert!(text.contains("Simulation debugger"), "{text}");
        assert!(text.contains("Synthetic simulation only"), "{text}");
        assert!(text.contains("Step 0 of 256"), "{text}");
        assert!(text.contains("Current: s"), "{text}");
        assert!(text.contains("Breakpoint a"), "{text}");
        assert!(!text.contains("Publish"), "{text}");
        assert!(!live.button_disabled("Step"), "{text}");
        assert!(live.button_disabled("Resume"), "{text}");
        assert!(live.button_disabled("Reset"), "{text}");
    }

    #[test]
    fn debugger_step_and_continue_advance_the_trace() {
        let mut live = live_debug(chain(), DebugInput::default());
        live.click("Step");
        let text = live.text();
        assert!(text.contains("Step 1 of 256"), "{text}");
        assert!(text.contains("s (Start)"), "{text}");
        assert!(text.contains("Current: a"), "{text}");
        live.click("Continue");
        let text = live.text();
        assert!(text.contains("Status: Finished"), "{text}");
        assert!(text.contains("finished e"), "{text}");
        assert!(text.contains("Current: none"), "{text}");
        assert!(live.button_disabled("Step"), "{text}");
        assert!(live.button_disabled("Continue"), "{text}");
        assert!(!live.button_disabled("Reset"), "{text}");
        live.click("Reset");
        let text = live.text();
        assert!(text.contains("Step 0 of 256"), "{text}");
        assert!(text.contains("No steps yet"), "{text}");
    }

    #[test]
    fn debugger_breakpoint_toggle_pauses_until_resumed() {
        let mut live = live_debug(chain(), DebugInput::default());
        live.click("Breakpoint a");
        live.click("Continue");
        let text = live.text();
        assert!(text.contains("Status: Paused at breakpoint"), "{text}");
        assert!(text.contains("breakpoint a"), "{text}");
        assert!(text.contains("Current: a"), "{text}");
        assert!(live.button_disabled("Step"), "{text}");
        assert!(!live.button_disabled("Resume"), "{text}");
        live.click("Resume");
        live.click("Continue");
        let text = live.text();
        assert!(text.contains("Status: Finished"), "{text}");
        assert!(text.contains("a (Task) via e1"), "{text}");
    }

    #[test]
    fn debugger_controls_disable_at_the_step_budget_until_reset() {
        let input = DebugInput::with_limits(limits(2, 8)).unwrap();
        let mut live = live_debug(chain(), input);
        live.click("Step");
        live.click("Step");
        let text = live.text();
        assert!(text.contains("Step 2 of 2"), "{text}");
        assert!(live.button_disabled("Step"), "{text}");
        assert!(live.button_disabled("Continue"), "{text}");
        assert!(!live.button_disabled("Reset"), "{text}");
        live.click("Reset");
        let text = live.text();
        assert!(text.contains("Step 0 of 2"), "{text}");
        assert!(!live.button_disabled("Step"), "{text}");
    }

    #[test]
    fn debugger_invalid_projection_renders_the_error_state() {
        let mut invalid = chain();
        invalid.nodes.retain(|node| node.id != "e");
        let live = live_debug(invalid, DebugInput::default());
        let text = live.text();
        assert!(text.contains("Synthetic simulation only"), "{text}");
        assert!(
            text.contains("The projected graph or simulation input is invalid."),
            "{text}"
        );
        assert!(!text.contains("Publish"), "{text}");
    }

    #[test]
    fn debugger_switching_to_an_invalid_projection_renders_the_error_state() {
        let mut live = live_debug(chain(), DebugInput::default());
        live.click("Step");
        let text = live.text();
        assert!(text.contains("Step 1 of 256"), "{text}");
        assert!(text.contains("s (Start)"), "{text}");
        let mut invalid = chain();
        invalid.nodes.retain(|node| node.id != "e");
        live.set(DebugPayload {
            document: invalid,
            input: DebugInput::default(),
        });
        let text = live.text();
        assert!(
            text.contains("The projected graph or simulation input is invalid."),
            "{text}"
        );
        assert!(!text.contains("Step"), "{text}");
        assert!(!text.contains("s (Start)"), "{text}");
        assert!(!text.contains("Current:"), "{text}");
    }

    #[test]
    fn debugger_document_change_clears_stale_trace_without_owner_actions() {
        let mut live = live_debug(chain(), DebugInput::default());
        live.click("Step");
        live.click("Step");
        let text = live.text();
        assert!(text.contains("Step 2 of 256"), "{text}");
        assert!(text.contains("visited"), "{text}");
        live.set(DebugPayload {
            document: looped(),
            input: DebugInput::default(),
        });
        let text = live.text();
        assert!(text.contains("Step 0 of 256"), "{text}");
        assert!(text.contains("No steps yet"), "{text}");
        assert!(text.contains("Current: s"), "{text}");
        assert!(!text.contains("visited"), "{text}");
        assert!(!text.contains("Publish"), "{text}");
        assert!(!text.contains("Execute"), "{text}");
        live.click("Continue");
        let text = live.text();
        assert!(text.contains("Status: Stopped at loop bound"), "{text}");
        assert!(!text.contains("Publish"), "{text}");
        assert!(!text.contains("Execute"), "{text}");
    }

    #[test]
    fn debugger_step_stops_on_failed_execution_until_reset() {
        let mut live = live_debug(branch_condition(), DebugInput::default());
        live.click("Continue");
        let text = live.text();
        assert!(text.contains("Stopped at c with no outgoing connection."), "{text}");
        assert!(text.contains("Status: Failed"), "{text}");
        assert!(!text.contains("Status: Running"), "{text}");
        assert!(text.contains("Failed: c"), "{text}");
        assert!(live.button_disabled("Step"), "{text}");
        assert!(live.button_disabled("Continue"), "{text}");
        assert!(!live.button_disabled("Reset"), "{text}");
        live.click("Reset");
        let text = live.text();
        assert!(text.contains("Status: Running"), "{text}");
        assert!(text.contains("Step 0 of 256"), "{text}");
        assert!(!text.contains("Failed: c"), "{text}");
        assert!(!live.button_disabled("Step"), "{text}");
    }

    #[test]
    fn failed_node_tracks_budget_exhaustion_and_clears_on_reset() {
        let input = DebugInput::with_limits(limits(2, 8)).unwrap();
        let mut state = debug(chain(), input);
        assert_eq!(state.failed_node(), None);
        state.step().unwrap();
        state.step().unwrap();
        assert_eq!(state.failed_node(), None);
        assert_eq!(state.step(), Err(GraphDebugError::BudgetExhausted));
        assert_eq!(state.failed_node(), Some("b"));
        assert_eq!(state.current_node(), Some("b"));
        assert_eq!(
            graph_debug_error_copy(&GraphDebugError::BudgetExhausted),
            "The simulation step budget is exhausted."
        );
        state.reset();
        assert_eq!(state.failed_node(), None);
        assert_eq!(state.current_node(), Some("s"));
    }

    #[test]
    fn failed_node_is_the_loop_node_at_the_loop_bound() {
        let input = DebugInput::with_limits(limits(100, 2)).unwrap();
        let mut state = debug(looped(), input);
        assert_eq!(state.failed_node(), None);
        assert_eq!(state.run(100).unwrap(), DebugStatus::Stopped);
        assert_eq!(state.failed_node(), Some("l"));
        assert_eq!(state.current_node(), None);
        state.reset();
        assert_eq!(state.failed_node(), None);
    }

    #[test]
    fn finished_and_paused_runs_have_no_failed_node() {
        let mut finished = debug(chain(), DebugInput::default());
        assert_eq!(finished.run(10).unwrap(), DebugStatus::Finished);
        assert_eq!(finished.failed_node(), None);
        let mut paused = debug(chain(), DebugInput::default());
        paused.set_breakpoint("a").unwrap();
        assert_eq!(paused.run(10).unwrap(), DebugStatus::Paused);
        assert_eq!(paused.failed_node(), None);
    }

    #[test]
    fn trace_projection_redacts_unapproved_label_and_config_payloads() {
        let mut document = chain();
        for node in &mut document.nodes {
            node.label = Some("hidden-node-label".to_owned());
        }
        for node in document
            .nodes
            .iter_mut()
            .filter(|node| node.kind == GraphNodeKind::Task)
        {
            node.config = Some(
                "{\"tokenField\":\"hidden-token-value\",\"payloadField\":\"hidden-payload-value\"}"
                    .to_owned(),
            );
        }
        for edge in &mut document.edges {
            edge.label = Some("hidden-edge-label".to_owned());
            edge.config = Some("{\"edgeField\":\"hidden-edge-value\"}".to_owned());
        }
        let mut state = debug(document, DebugInput::default());
        assert_eq!(state.run(10).unwrap(), DebugStatus::Finished);
        let lines = trace_projection(state.trace());
        assert!(!lines.is_empty());
        let projected = lines.join("\n");
        let traced = format!("{:?}", state.trace());
        for secret in [
            "hidden-node-label",
            "tokenField",
            "hidden-token-value",
            "payloadField",
            "hidden-payload-value",
            "hidden-edge-label",
            "edgeField",
            "hidden-edge-value",
        ] {
            assert!(!projected.contains(secret), "{secret} in {projected}");
            assert!(!traced.contains(secret), "{secret} in {traced}");
        }
        assert!(projected.contains("s (Start)"), "{projected}");
        assert!(projected.contains("finished e"), "{projected}");
    }

    #[test]
    fn debugger_marks_the_failed_node_and_redacts_payloads_in_the_trace() {
        let mut document = looped();
        for node in &mut document.nodes {
            node.label = Some("hidden-node-label".to_owned());
        }
        for node in document
            .nodes
            .iter_mut()
            .filter(|node| node.kind != GraphNodeKind::Start && node.kind != GraphNodeKind::End)
        {
            node.config =
                Some("{\"tokenField\":\"hidden-token-value\"}".to_owned());
        }
        for edge in &mut document.edges {
            edge.label = Some("hidden-edge-label".to_owned());
            edge.config = Some("{\"edgeField\":\"hidden-edge-value\"}".to_owned());
        }
        let input = DebugInput::with_limits(limits(100, 2)).unwrap();
        let mut live = live_debug(document, input);
        live.click("Continue");
        let text = live.text();
        assert!(text.contains("Status: Stopped at loop bound"), "{text}");
        assert!(text.contains("Failed: l"), "{text}");
        assert!(text.contains("l (Loop) failed"), "{text}");
        assert!(text.contains("loop bound l"), "{text}");
        for secret in [
            "hidden-node-label",
            "tokenField",
            "hidden-token-value",
            "hidden-edge-label",
            "edgeField",
            "hidden-edge-value",
            "conditionId",
            "maxIterations",
        ] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
}
