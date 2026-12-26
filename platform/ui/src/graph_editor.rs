use dioxus::html::InteractionLocation;
use dioxus::html::input_data::MouseButton;
use dioxus::prelude::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;

use crate::workspace_editor::key_dir;
use crate::workspace_grid::{MEDIUM_MIN_WIDTH, MoveDir, WIDE_MIN_WIDTH};

pub const GRAPH_SCHEMA_VERSION: u32 = 1;
pub const GRAPH_MAX_NODES: usize = 512;
pub const GRAPH_MAX_EDGES: usize = 2048;
pub const GRAPH_MAX_ID_CHARS: usize = 128;
pub const GRAPH_MAX_LABEL_CHARS: usize = 512;
pub const GRAPH_MAX_CONFIG_CHARS: usize = 16_384;
pub const GRAPH_MAX_HISTORY: usize = 64;
pub const GRAPH_CANVAS_MAX: u32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GraphNodeKind {
    Start,
    End,
    Task,
    Approval,
    Condition,
    Loop,
    Split,
    Join,
}

impl GraphNodeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::End => "End",
            Self::Task => "Task",
            Self::Approval => "Approval",
            Self::Condition => "Condition",
            Self::Loop => "Loop",
            Self::Split => "Split",
            Self::Join => "Join",
        }
    }

    pub fn wire(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::End => "end",
            Self::Task => "task",
            Self::Approval => "approval",
            Self::Condition => "condition",
            Self::Loop => "loop",
            Self::Split => "split",
            Self::Join => "join",
        }
    }

    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "start" => Some(Self::Start),
            "end" => Some(Self::End),
            "task" => Some(Self::Task),
            "approval" => Some(Self::Approval),
            "condition" => Some(Self::Condition),
            "loop" => Some(Self::Loop),
            "split" => Some(Self::Split),
            "join" => Some(Self::Join),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GraphEdgeKind {
    Next,
    Back,
}

impl GraphEdgeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Next => "Next",
            Self::Back => "Back",
        }
    }

    pub fn wire(self) -> &'static str {
        match self {
            Self::Next => "next",
            Self::Back => "back",
        }
    }

    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "next" => Some(Self::Next),
            "back" => Some(Self::Back),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphNodeView {
    pub id: String,
    pub kind: GraphNodeKind,
    pub label: Option<String>,
    pub config: Option<String>,
    pub order: u32,
    pub x: u32,
    pub y: u32,
}

impl GraphNodeView {
    pub fn new(id: impl Into<String>, kind: GraphNodeKind, order: u32, x: u32, y: u32) -> Self {
        Self {
            id: id.into(),
            kind,
            label: None,
            config: None,
            order,
            x,
            y,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphEdgeView {
    pub id: String,
    pub from: String,
    pub to: String,
    pub kind: GraphEdgeKind,
    pub label: Option<String>,
    pub config: Option<String>,
}

impl GraphEdgeView {
    pub fn new(
        id: impl Into<String>,
        from: impl Into<String>,
        to: impl Into<String>,
        kind: GraphEdgeKind,
    ) -> Self {
        Self {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            kind,
            label: None,
            config: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphDocumentView {
    pub schema_version: u32,
    pub nodes: Vec<GraphNodeView>,
    pub edges: Vec<GraphEdgeView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphWireNode {
    pub id: String,
    pub kind: GraphNodeKind,
    pub label: Option<String>,
    pub config: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphWireEdge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub kind: GraphEdgeKind,
    pub label: Option<String>,
    pub config: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphWireDocument {
    pub schema_version: u32,
    pub nodes: Vec<GraphWireNode>,
    pub edges: Vec<GraphWireEdge>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphBreakpoint {
    Wide,
    Medium,
    #[default]
    Compact,
}

impl GraphBreakpoint {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wide => "Wide",
            Self::Medium => "Medium",
            Self::Compact => "Compact",
        }
    }

    pub fn width(self) -> u32 {
        match self {
            Self::Wide => WIDE_MIN_WIDTH,
            Self::Medium => MEDIUM_MIN_WIDTH,
            Self::Compact => MEDIUM_MIN_WIDTH.saturating_sub(1),
        }
    }
}

pub fn graph_breakpoint_for_width(width: u32) -> GraphBreakpoint {
    if width >= WIDE_MIN_WIDTH {
        GraphBreakpoint::Wide
    } else if width >= MEDIUM_MIN_WIDTH {
        GraphBreakpoint::Medium
    } else {
        GraphBreakpoint::Compact
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphValidationError {
    UnsupportedVersion(u32),
    EmptyNodes,
    TooManyNodes,
    TooManyEdges,
    InvalidId(String),
    DuplicateNode(String),
    InvalidLabel(String),
    InvalidConfig(String),
    StartCount(usize),
    MissingEnd,
    DuplicateEdge(String),
    DuplicateLink(String, String, GraphEdgeKind),
    UnknownNode(String),
    SelfEdge(String),
    EndSource(String),
    StartTarget(String),
    BackTargetNotLoop(String),
    Unreachable(String),
    NoPathToEnd(String),
    PortMismatch(String),
    NextCycle,
    PositionOutOfBounds(String),
}

impl fmt::Display for GraphValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported graph schema version: {version}")
            }
            Self::EmptyNodes => write!(f, "graph has no nodes"),
            Self::TooManyNodes => write!(f, "graph exceeds the maximum node count"),
            Self::TooManyEdges => write!(f, "graph exceeds the maximum edge count"),
            Self::InvalidId(id) => write!(f, "invalid node or edge id: {id}"),
            Self::DuplicateNode(id) => write!(f, "duplicate node id: {id}"),
            Self::InvalidLabel(id) => write!(f, "invalid label for: {id}"),
            Self::InvalidConfig(id) => write!(f, "invalid config for: {id}"),
            Self::StartCount(count) => {
                write!(f, "graph must have exactly one start node, found {count}")
            }
            Self::MissingEnd => write!(f, "graph has no end node"),
            Self::DuplicateEdge(id) => write!(f, "duplicate edge id: {id}"),
            Self::DuplicateLink(from, to, kind) => {
                write!(
                    f,
                    "duplicate {} connection from {from} to {to}",
                    kind.label()
                )
            }
            Self::UnknownNode(id) => write!(f, "unknown node id: {id}"),
            Self::SelfEdge(id) => write!(f, "connection {id} links a node to itself"),
            Self::EndSource(id) => write!(f, "connection {id} starts at an end node"),
            Self::StartTarget(id) => write!(f, "connection {id} ends at the start node"),
            Self::BackTargetNotLoop(id) => {
                write!(f, "back connection {id} must end at a loop node")
            }
            Self::Unreachable(id) => write!(f, "node {id} is not reachable from the start"),
            Self::NoPathToEnd(id) => write!(f, "node {id} cannot reach an end node"),
            Self::PortMismatch(id) => write!(
                f,
                "node {id} has the wrong number of connections for its kind"
            ),
            Self::NextCycle => write!(f, "next connections contain a cycle"),
            Self::PositionOutOfBounds(id) => write!(f, "node {id} is outside the canvas"),
        }
    }
}

impl std::error::Error for GraphValidationError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphEditError {
    Locked,
    Pending,
    UnknownNode(String),
    UnknownEdge(String),
    NoLinkSource,
    NoAnchorEdge,
    Rejected(GraphValidationError),
}

impl fmt::Display for GraphEditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locked => write!(f, "graph editor is not editable"),
            Self::Pending => write!(f, "previous edit is awaiting a decision"),
            Self::UnknownNode(id) => write!(f, "unknown node id: {id}"),
            Self::UnknownEdge(id) => write!(f, "unknown edge id: {id}"),
            Self::NoLinkSource => write!(f, "no link source node is selected"),
            Self::NoAnchorEdge => write!(f, "no edge is available for the new node"),
            Self::Rejected(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for GraphEditError {}

fn graph_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= GRAPH_MAX_ID_CHARS
        && !value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn graph_label_ok(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= GRAPH_MAX_LABEL_CHARS
        && !value.chars().any(char::is_control)
}

fn graph_config_ok(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= GRAPH_MAX_CONFIG_CHARS
        && !value.contains('\0')
}

pub(crate) fn split_join_of(node_id: &str, config: &str) -> Option<String> {
    let value = erpx_client::wire::json_value(config).ok()?;
    if value.as_object().is_none_or(|fields| fields.len() != 1) {
        return None;
    }
    let join = erpx_client::wire::text_of(&value, "join")?;
    if join == node_id || !graph_id_ok(join) {
        return None;
    }
    Some(join.to_owned())
}

fn sorted_node_ids(nodes: &[GraphNodeView]) -> Vec<String> {
    let mut sorted: Vec<&GraphNodeView> = nodes.iter().collect();
    sorted.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
    sorted.iter().map(|node| node.id.clone()).collect()
}

fn reachable_ids(edges: &[GraphEdgeView], roots: &[String], reverse: bool) -> HashSet<String> {
    let mut seen: HashSet<String> = roots.iter().cloned().collect();
    let mut queue: VecDeque<String> = roots.iter().cloned().collect();
    while let Some(current) = queue.pop_front() {
        for edge in edges {
            let next = if reverse {
                (edge.to == current).then(|| edge.from.clone())
            } else {
                (edge.from == current).then(|| edge.to.clone())
            };
            if let Some(next) = next {
                if seen.insert(next.clone()) {
                    queue.push_back(next);
                }
            }
        }
    }
    seen
}

fn check_parallel_scope(
    document: &GraphDocumentView,
    by_id: &HashMap<&str, &GraphNodeView>,
    split_joins: &[(String, String)],
    join_owner: &HashMap<&str, &str>,
) -> Result<(), GraphValidationError> {
    let mut next_out: HashMap<&str, Vec<&str>> =
        by_id.keys().map(|id| (*id, Vec::new())).collect();
    for edge in &document.edges {
        if edge.kind == GraphEdgeKind::Next {
            if let Some(targets) = next_out.get_mut(edge.from.as_str()) {
                targets.push(edge.to.as_str());
            }
        }
    }
    let mut owner: HashMap<&str, (&str, &str)> = HashMap::new();
    for (split, join) in split_joins {
        let split = split.as_str();
        let join = join.as_str();
        let heads = next_out.get(split).ok_or_else(|| {
            GraphValidationError::PortMismatch(split.to_owned())
        })?;
        let mut distinct: HashSet<&str> = HashSet::new();
        if heads.len() < 2 || heads.iter().any(|head| !distinct.insert(*head)) {
            return Err(GraphValidationError::PortMismatch(split.to_owned()));
        }
        for head in heads.clone() {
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
                let node = by_id
                    .get(current)
                    .ok_or_else(|| GraphValidationError::PortMismatch(split.to_owned()))?;
                match node.kind {
                    GraphNodeKind::Task | GraphNodeKind::Approval | GraphNodeKind::Condition => {}
                    _ => {
                        return Err(GraphValidationError::PortMismatch(split.to_owned()));
                    }
                }
                if let Some(targets) = next_out.get(current) {
                    for target in targets.clone() {
                        if visited.insert(target) {
                            queue.push_back(target);
                        }
                    }
                }
            }
            if !converged {
                return Err(GraphValidationError::PortMismatch(split.to_owned()));
            }
            for member in &visited {
                if *member == join {
                    continue;
                }
                if owner.insert(*member, (split, head)).is_some() {
                    return Err(GraphValidationError::PortMismatch(split.to_owned()));
                }
            }
        }
    }
    let split_join: HashMap<&str, &str> = split_joins
        .iter()
        .map(|(split, join)| (split.as_str(), join.as_str()))
        .collect();
    for edge in &document.edges {
        let from_owner = owner.get(edge.from.as_str()).copied();
        let to_owner = owner.get(edge.to.as_str()).copied();
        match edge.kind {
            GraphEdgeKind::Back => {
                if let Some((split, _)) = from_owner.or(to_owner) {
                    return Err(GraphValidationError::PortMismatch(split.to_owned()));
                }
            }
            GraphEdgeKind::Next => {
                if let Some((split, head)) = to_owner {
                    let allowed = from_owner == Some((split, head))
                        || (edge.from.as_str() == split && edge.to.as_str() == head);
                    if !allowed {
                        return Err(GraphValidationError::PortMismatch(split.to_owned()));
                    }
                }
                if let Some((split, head)) = from_owner {
                    let join = split_join.get(split).ok_or_else(|| {
                        GraphValidationError::PortMismatch(split.to_owned())
                    })?;
                    if edge.to.as_str() != *join && to_owner != Some((split, head)) {
                        return Err(GraphValidationError::PortMismatch(split.to_owned()));
                    }
                }
                if by_id
                    .get(edge.to.as_str())
                    .is_some_and(|node| node.kind == GraphNodeKind::Join)
                {
                    let split = join_owner.get(edge.to.as_str()).ok_or_else(|| {
                        GraphValidationError::PortMismatch(edge.to.clone())
                    })?;
                    let allowed = edge.from.as_str() == *split
                        || from_owner.map(|(owner_split, _)| owner_split) == Some(*split);
                    if !allowed {
                        return Err(GraphValidationError::PortMismatch(split.to_string()));
                    }
                }
            }
        }
    }
    Ok(())
}

pub fn validate_graph(document: &GraphDocumentView) -> Result<(), GraphValidationError> {
    if document.schema_version != GRAPH_SCHEMA_VERSION {
        return Err(GraphValidationError::UnsupportedVersion(
            document.schema_version,
        ));
    }
    if document.nodes.is_empty() {
        return Err(GraphValidationError::EmptyNodes);
    }
    if document.nodes.len() > GRAPH_MAX_NODES {
        return Err(GraphValidationError::TooManyNodes);
    }
    if document.edges.len() > GRAPH_MAX_EDGES {
        return Err(GraphValidationError::TooManyEdges);
    }
    let mut by_id: HashMap<&str, &GraphNodeView> = HashMap::new();
    let mut starts = 0usize;
    let mut ends: Vec<String> = Vec::new();
    let mut split_joins: Vec<(String, String)> = Vec::new();
    for node in &document.nodes {
        if !graph_id_ok(&node.id) {
            return Err(GraphValidationError::InvalidId(node.id.clone()));
        }
        if node.x > GRAPH_CANVAS_MAX || node.y > GRAPH_CANVAS_MAX {
            return Err(GraphValidationError::PositionOutOfBounds(node.id.clone()));
        }
        if by_id.insert(node.id.as_str(), node).is_some() {
            return Err(GraphValidationError::DuplicateNode(node.id.clone()));
        }
        if let Some(label) = &node.label {
            if !graph_label_ok(label) {
                return Err(GraphValidationError::InvalidLabel(node.id.clone()));
            }
        }
        let config_ok = match node.kind {
            GraphNodeKind::Start | GraphNodeKind::End | GraphNodeKind::Join => {
                node.config.is_none()
            }
            GraphNodeKind::Condition | GraphNodeKind::Loop => node
                .config
                .as_ref()
                .is_some_and(|config| graph_config_ok(config)),
            GraphNodeKind::Task | GraphNodeKind::Approval => node
                .config
                .as_ref()
                .is_none_or(|config| graph_config_ok(config)),
            GraphNodeKind::Split => node.config.as_ref().is_some_and(|config| {
                graph_config_ok(config) && split_join_of(&node.id, config).is_some()
            }),
        };
        if !config_ok {
            return Err(GraphValidationError::InvalidConfig(node.id.clone()));
        }
        if node.kind == GraphNodeKind::Split {
            if let Some(join) = node
                .config
                .as_ref()
                .and_then(|config| split_join_of(&node.id, config))
            {
                split_joins.push((node.id.clone(), join));
            }
        }
        match node.kind {
            GraphNodeKind::Start => starts += 1,
            GraphNodeKind::End => ends.push(node.id.clone()),
            _ => {}
        }
    }
    if starts != 1 {
        return Err(GraphValidationError::StartCount(starts));
    }
    if ends.is_empty() {
        return Err(GraphValidationError::MissingEnd);
    }
    let mut join_owner: HashMap<&str, &str> = HashMap::new();
    for (split, join) in &split_joins {
        let target_ok = by_id
            .get(join.as_str())
            .is_some_and(|target| target.kind == GraphNodeKind::Join);
        if !target_ok {
            return Err(GraphValidationError::InvalidConfig(split.clone()));
        }
        if join_owner.insert(join.as_str(), split.as_str()).is_some() {
            return Err(GraphValidationError::InvalidConfig(split.clone()));
        }
    }
    for node in &document.nodes {
        if node.kind == GraphNodeKind::Join
            && !join_owner.contains_key(node.id.as_str())
        {
            return Err(GraphValidationError::InvalidConfig(node.id.clone()));
        }
    }
    let mut edge_ids: HashSet<&str> = HashSet::new();
    let mut links: HashSet<(&str, &str, GraphEdgeKind)> = HashSet::new();
    for edge in &document.edges {
        if !graph_id_ok(&edge.id) || !edge_ids.insert(edge.id.as_str()) {
            if graph_id_ok(&edge.id) {
                return Err(GraphValidationError::DuplicateEdge(edge.id.clone()));
            }
            return Err(GraphValidationError::InvalidId(edge.id.clone()));
        }
        if let Some(label) = &edge.label {
            if !graph_label_ok(label) {
                return Err(GraphValidationError::InvalidLabel(edge.id.clone()));
            }
        }
        if let Some(config) = &edge.config {
            if !graph_config_ok(config) {
                return Err(GraphValidationError::InvalidConfig(edge.id.clone()));
            }
        }
        if edge.from == edge.to {
            return Err(GraphValidationError::SelfEdge(edge.id.clone()));
        }
        let Some(source) = by_id.get(edge.from.as_str()) else {
            return Err(GraphValidationError::UnknownNode(edge.from.clone()));
        };
        let Some(target) = by_id.get(edge.to.as_str()) else {
            return Err(GraphValidationError::UnknownNode(edge.to.clone()));
        };
        if !links.insert((edge.from.as_str(), edge.to.as_str(), edge.kind)) {
            return Err(GraphValidationError::DuplicateLink(
                edge.from.clone(),
                edge.to.clone(),
                edge.kind,
            ));
        }
        if edge.kind == GraphEdgeKind::Back && target.kind != GraphNodeKind::Loop {
            return Err(GraphValidationError::BackTargetNotLoop(edge.id.clone()));
        }
        if source.kind == GraphNodeKind::End {
            return Err(GraphValidationError::EndSource(edge.id.clone()));
        }
        if target.kind == GraphNodeKind::Start {
            return Err(GraphValidationError::StartTarget(edge.id.clone()));
        }
    }
    let start_id = document
        .nodes
        .iter()
        .find(|node| node.kind == GraphNodeKind::Start)
        .map(|node| node.id.clone())
        .ok_or(GraphValidationError::StartCount(starts))?;
    let forward = reachable_ids(&document.edges, std::slice::from_ref(&start_id), false);
    let backward = reachable_ids(&document.edges, &ends, true);
    for node in &document.nodes {
        if !forward.contains(&node.id) {
            return Err(GraphValidationError::Unreachable(node.id.clone()));
        }
    }
    for node in &document.nodes {
        if !backward.contains(&node.id) {
            return Err(GraphValidationError::NoPathToEnd(node.id.clone()));
        }
    }
    let mut in_next: HashMap<&str, usize> = HashMap::new();
    let mut in_back: HashMap<&str, usize> = HashMap::new();
    let mut out_next: HashMap<&str, usize> = HashMap::new();
    let mut out_back: HashMap<&str, usize> = HashMap::new();
    for node in &document.nodes {
        in_next.insert(node.id.as_str(), 0);
        in_back.insert(node.id.as_str(), 0);
        out_next.insert(node.id.as_str(), 0);
        out_back.insert(node.id.as_str(), 0);
    }
    for edge in &document.edges {
        match edge.kind {
            GraphEdgeKind::Next => {
                *out_next.entry(edge.from.as_str()).or_default() += 1;
                *in_next.entry(edge.to.as_str()).or_default() += 1;
            }
            GraphEdgeKind::Back => {
                *out_back.entry(edge.from.as_str()).or_default() += 1;
                *in_back.entry(edge.to.as_str()).or_default() += 1;
            }
        }
    }
    for node in &document.nodes {
        let id = node.id.as_str();
        let ports_ok = match node.kind {
            GraphNodeKind::Start => out_next[id] == 1 && out_back[id] == 0,
            GraphNodeKind::End => out_next[id] == 0 && out_back[id] == 0,
            GraphNodeKind::Task | GraphNodeKind::Approval => out_next[id] + out_back[id] == 1,
            GraphNodeKind::Condition => out_next[id] >= 2 && out_back[id] == 0,
            GraphNodeKind::Split => out_next[id] >= 2 && out_back[id] == 0,
            GraphNodeKind::Join => {
                in_next[id] >= 2 && in_back[id] == 0 && out_next[id] == 1 && out_back[id] == 0
            }
            GraphNodeKind::Loop => {
                in_next[id] == 1 && in_back[id] == 1 && out_next[id] == 1 && out_back[id] == 0
            }
        };
        if !ports_ok {
            return Err(GraphValidationError::PortMismatch(node.id.clone()));
        }
    }
    let mut indegree: HashMap<&str, usize> = in_next;
    let mut queue: VecDeque<&str> = indegree
        .iter()
        .filter(|(_, degree)| **degree == 0)
        .map(|(id, _)| *id)
        .collect();
    let mut visited = 0usize;
    while let Some(current) = queue.pop_front() {
        visited += 1;
        for edge in &document.edges {
            if edge.kind == GraphEdgeKind::Next && edge.from == current {
                let degree = indegree.entry(edge.to.as_str()).or_default();
                *degree = degree.saturating_sub(1);
                if *degree == 0 {
                    queue.push_back(edge.to.as_str());
                }
            }
        }
    }
    if visited != document.nodes.len() {
        return Err(GraphValidationError::NextCycle);
    }
    check_parallel_scope(document, &by_id, &split_joins, &join_owner)?;
    Ok(())
}

pub fn graph_layout(nodes: &[GraphNodeView], edges: &[GraphEdgeView]) -> Vec<(String, u32, u32)> {
    let ordered = sorted_node_ids(nodes);
    let mut depth: HashMap<String, u32> = HashMap::new();
    let start_ids: Vec<String> = nodes
        .iter()
        .filter(|node| node.kind == GraphNodeKind::Start)
        .map(|node| node.id.clone())
        .collect();
    let mut queue: VecDeque<String> = VecDeque::new();
    for id in &start_ids {
        if depth.insert(id.clone(), 0).is_none() {
            queue.push_back(id.clone());
        }
    }
    while let Some(current) = queue.pop_front() {
        let current_depth = depth[&current];
        let mut next_ids: Vec<String> = edges
            .iter()
            .filter(|edge| edge.kind == GraphEdgeKind::Next && edge.from == current)
            .map(|edge| edge.to.clone())
            .collect();
        next_ids.sort_by(|a, b| {
            let key = |id: &String| {
                nodes
                    .iter()
                    .find(|node| &node.id == id)
                    .map(|node| (node.order, node.id.clone()))
                    .unwrap_or((u32::MAX, id.clone()))
            };
            key(a).cmp(&key(b))
        });
        for next in next_ids {
            if !depth.contains_key(&next) {
                depth.insert(next.clone(), current_depth.saturating_add(1));
                queue.push_back(next);
            }
        }
    }
    let deepest = depth.values().copied().max().unwrap_or(0);
    let stray_depth = deepest.saturating_add(1);
    for id in &ordered {
        depth.entry(id.clone()).or_insert(stray_depth);
    }
    let max_depth = depth.values().copied().max().unwrap_or(0);
    let mut by_depth: Vec<Vec<String>> =
        vec![Vec::new(); usize::try_from(max_depth).unwrap_or(0) + 1];
    for id in &ordered {
        let layer = usize::try_from(depth[id]).unwrap_or(0);
        by_depth[layer].push(id.clone());
    }
    let mut placed: HashMap<String, (u32, u32)> = HashMap::new();
    for (layer, ids) in by_depth.iter().enumerate() {
        let x = if max_depth == 0 {
            500
        } else {
            80 + 840 * u32::try_from(layer).unwrap_or(0) / max_depth
        };
        for (index, id) in ids.iter().enumerate() {
            let y = if ids.len() == 1 {
                500
            } else {
                100 + 800 * u32::try_from(index).unwrap_or(0)
                    / u32::try_from(ids.len() - 1).unwrap_or(1)
            };
            placed.insert(id.clone(), (x, y));
        }
    }
    ordered
        .iter()
        .map(|id| {
            let (x, y) = placed.get(id).copied().unwrap_or((500, 500));
            (id.clone(), x, y)
        })
        .collect()
}

impl GraphDocumentView {
    pub fn new(nodes: Vec<GraphNodeView>, edges: Vec<GraphEdgeView>) -> Self {
        Self {
            schema_version: GRAPH_SCHEMA_VERSION,
            nodes,
            edges,
        }
    }

    pub fn validate(&self) -> Result<(), GraphValidationError> {
        validate_graph(self)
    }

    pub fn node(&self, id: &str) -> Option<&GraphNodeView> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn edge(&self, id: &str) -> Option<&GraphEdgeView> {
        self.edges.iter().find(|edge| edge.id == id)
    }

    pub fn order(&self) -> Vec<String> {
        sorted_node_ids(&self.nodes)
    }

    pub fn wire(&self) -> GraphWireDocument {
        let mut sorted: Vec<&GraphNodeView> = self.nodes.iter().collect();
        sorted.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
        GraphWireDocument {
            schema_version: self.schema_version,
            nodes: sorted
                .iter()
                .map(|node| GraphWireNode {
                    id: node.id.clone(),
                    kind: node.kind,
                    label: node.label.clone(),
                    config: node.config.clone(),
                })
                .collect(),
            edges: self
                .edges
                .iter()
                .map(|edge| GraphWireEdge {
                    id: edge.id.clone(),
                    from: edge.from.clone(),
                    to: edge.to.clone(),
                    kind: edge.kind,
                    label: edge.label.clone(),
                    config: edge.config.clone(),
                })
                .collect(),
        }
    }

    pub fn from_wire(wire: GraphWireDocument) -> Result<Self, GraphEditError> {
        let mut nodes: Vec<GraphNodeView> = wire
            .nodes
            .iter()
            .enumerate()
            .map(|(index, node)| GraphNodeView {
                id: node.id.clone(),
                kind: node.kind,
                label: node.label.clone(),
                config: node.config.clone(),
                order: u32::try_from(index).unwrap_or(u32::MAX),
                x: 500,
                y: 500,
            })
            .collect();
        let edges: Vec<GraphEdgeView> = wire
            .edges
            .iter()
            .map(|edge| GraphEdgeView {
                id: edge.id.clone(),
                from: edge.from.clone(),
                to: edge.to.clone(),
                kind: edge.kind,
                label: edge.label.clone(),
                config: edge.config.clone(),
            })
            .collect();
        for (id, x, y) in graph_layout(&nodes, &edges) {
            if let Some(node) = nodes.iter_mut().find(|node| node.id == id) {
                node.x = x;
                node.y = y;
            }
        }
        let document = Self {
            schema_version: wire.schema_version,
            nodes,
            edges,
        };
        document.validate().map_err(GraphEditError::Rejected)?;
        Ok(document)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphEditorState {
    base: GraphDocumentView,
    document: GraphDocumentView,
    undo: Vec<GraphDocumentView>,
    redo: Vec<GraphDocumentView>,
    pending: Option<GraphDocumentView>,
    can_edit: bool,
    width: u32,
    selected_node: Option<String>,
    selected_edge: Option<String>,
    link_source: Option<String>,
    error: Option<GraphValidationError>,
}

impl GraphEditorState {
    pub fn new(document: GraphDocumentView, can_edit: bool, width: u32) -> Self {
        Self {
            base: document.clone(),
            document,
            undo: Vec::new(),
            redo: Vec::new(),
            pending: None,
            can_edit,
            width,
            selected_node: None,
            selected_edge: None,
            link_source: None,
            error: None,
        }
    }

    pub fn base(&self) -> &GraphDocumentView {
        &self.base
    }

    pub fn document(&self) -> &GraphDocumentView {
        &self.document
    }

    pub fn can_edit(&self) -> bool {
        self.can_edit
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn breakpoint(&self) -> GraphBreakpoint {
        graph_breakpoint_for_width(self.width)
    }

    pub fn error(&self) -> Option<&GraphValidationError> {
        self.error.as_ref()
    }

    pub fn validation(&self) -> Result<(), GraphValidationError> {
        self.document.validate()
    }

    pub fn selected_node(&self) -> Option<&str> {
        self.selected_node.as_deref()
    }

    pub fn selected_edge(&self) -> Option<&str> {
        self.selected_edge.as_deref()
    }

    pub fn link_source(&self) -> Option<&str> {
        self.link_source.as_deref()
    }

    pub fn order(&self) -> Vec<String> {
        self.document.order()
    }

    pub fn is_dirty(&self) -> bool {
        self.document != self.base
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn can_undo(&self) -> bool {
        self.can_edit && (self.pending.is_some() || !self.undo.is_empty())
    }

    pub fn can_redo(&self) -> bool {
        self.can_edit && self.pending.is_none() && !self.redo.is_empty()
    }

    pub fn set_can_edit(&mut self, can_edit: bool) {
        self.can_edit = can_edit;
        if !can_edit {
            self.selected_node = None;
            self.selected_edge = None;
            self.link_source = None;
        }
    }

    pub fn set_width(&mut self, width: u32) {
        self.width = width;
    }

    pub fn set_breakpoint(&mut self, breakpoint: GraphBreakpoint) {
        self.width = breakpoint.width();
    }

    pub fn select_node(&mut self, id: &str) -> bool {
        if self.document.node(id).is_some() {
            self.selected_node = Some(id.to_owned());
            self.selected_edge = None;
            true
        } else {
            false
        }
    }

    pub fn select_edge(&mut self, id: &str) -> bool {
        if self.document.edge(id).is_some() {
            self.selected_edge = Some(id.to_owned());
            self.selected_node = None;
            true
        } else {
            false
        }
    }

    pub fn deselect(&mut self) {
        self.selected_node = None;
        self.selected_edge = None;
    }

    pub fn sync(&mut self, document: GraphDocumentView) {
        self.base = document.clone();
        self.document = document;
        self.undo.clear();
        self.redo.clear();
        self.pending = None;
        self.error = None;
        self.prune_selection();
    }

    pub fn begin_link(&mut self, from: &str) -> Result<bool, GraphEditError> {
        self.guard_node(from)?;
        if self.link_source.as_deref() == Some(from) {
            self.link_source = None;
            return Ok(true);
        }
        self.link_source = Some(from.to_owned());
        self.selected_node = Some(from.to_owned());
        Ok(true)
    }

    pub fn cancel_link(&mut self) -> bool {
        self.link_source.take().is_some()
    }

    pub fn complete_link(
        &mut self,
        to: &str,
        kind: GraphEdgeKind,
    ) -> Result<String, GraphEditError> {
        let Some(from) = self.link_source.clone() else {
            return Err(GraphEditError::NoLinkSource);
        };
        let edge_id = self.connect(&from, to, kind)?;
        self.link_source = None;
        Ok(edge_id)
    }

    pub fn connect(
        &mut self,
        from: &str,
        to: &str,
        kind: GraphEdgeKind,
    ) -> Result<String, GraphEditError> {
        self.guard_node(from)?;
        self.guard_node(to)?;
        let edge_id = self.next_edge_id();
        let mut candidate = self.document.clone();
        candidate
            .edges
            .push(GraphEdgeView::new(edge_id.clone(), from, to, kind));
        self.apply(candidate)?;
        Ok(edge_id)
    }

    pub fn remove_edge(&mut self, edge_id: &str) -> Result<bool, GraphEditError> {
        self.guard_edge(edge_id)?;
        let was_selected = self.selected_edge.as_deref() == Some(edge_id);
        let source = self
            .document
            .edge(edge_id)
            .map(|edge| edge.from.clone());
        let mut candidate = self.document.clone();
        candidate.edges.retain(|edge| edge.id != edge_id);
        if !self.apply(candidate)? {
            return Ok(false);
        }
        if was_selected {
            if let Some(source) = source {
                if self.document.node(&source).is_some() {
                    self.selected_node = Some(source);
                    self.selected_edge = None;
                }
            }
        }
        Ok(true)
    }

    pub fn retarget_edge(
        &mut self,
        edge_id: &str,
        to: &str,
        kind: GraphEdgeKind,
    ) -> Result<bool, GraphEditError> {
        self.guard_edge(edge_id)?;
        self.guard_node(to)?;
        let mut candidate = self.document.clone();
        if let Some(edge) = candidate.edges.iter_mut().find(|edge| edge.id == edge_id) {
            edge.to = to.to_owned();
            edge.kind = kind;
        }
        self.apply(candidate)
    }

    pub fn move_node_by(&mut self, id: &str, dir: MoveDir) -> Result<bool, GraphEditError> {
        self.guard_node(id)?;
        let mut candidate = self.document.clone();
        let mut ids = candidate.order();
        let from = ids.iter().position(|existing| existing == id).unwrap_or(0);
        let to = match dir {
            MoveDir::Earlier => from.saturating_sub(1),
            MoveDir::Later => from.saturating_add(1).min(ids.len().saturating_sub(1)),
            MoveDir::First => 0,
            MoveDir::Last => ids.len().saturating_sub(1),
        };
        let moved = ids.remove(from);
        ids.insert(to, moved);
        set_node_orders(&mut candidate, &ids);
        self.apply(candidate)
    }

    pub fn drag_to(&mut self, id: &str, index: usize) -> Result<bool, GraphEditError> {
        self.guard_node(id)?;
        let mut candidate = self.document.clone();
        let mut ids = candidate.order();
        let from = ids.iter().position(|existing| existing == id).unwrap_or(0);
        let to = index.min(ids.len().saturating_sub(1));
        let moved = ids.remove(from);
        ids.insert(to, moved);
        set_node_orders(&mut candidate, &ids);
        self.apply(candidate)
    }

    pub fn move_node_xy(&mut self, id: &str, x: u32, y: u32) -> Result<bool, GraphEditError> {
        self.guard_node(id)?;
        let mut candidate = self.document.clone();
        if let Some(node) = candidate.nodes.iter_mut().find(|node| node.id == id) {
            node.x = x;
            node.y = y;
        }
        self.apply(candidate)
    }

    pub fn next_node_id(&self) -> String {
        let mut number = 1usize;
        loop {
            let candidate = format!("node-{number}");
            if self.document.node(&candidate).is_none() {
                return candidate;
            }
            number += 1;
        }
    }

    pub fn add_node(
        &mut self,
        new_id: &str,
        kind: GraphNodeKind,
    ) -> Result<String, GraphEditError> {
        self.guard_edit()?;
        let anchor_id = self
            .selected_node
            .as_deref()
            .and_then(|selected| {
                self.document
                    .edges
                    .iter()
                    .find(|edge| edge.from == selected && edge.kind == GraphEdgeKind::Next)
                    .map(|edge| edge.id.clone())
            })
            .or_else(|| {
                self.document
                    .nodes
                    .iter()
                    .find(|node| node.kind == GraphNodeKind::Start)
                    .and_then(|start| {
                        self.document
                            .edges
                            .iter()
                            .find(|edge| edge.from == start.id && edge.kind == GraphEdgeKind::Next)
                            .map(|edge| edge.id.clone())
                    })
            })
            .or_else(|| {
                self.document
                    .edges
                    .iter()
                    .find(|edge| edge.kind == GraphEdgeKind::Next)
                    .map(|edge| edge.id.clone())
            })
            .or_else(|| self.document.edges.first().map(|edge| edge.id.clone()))
            .ok_or(GraphEditError::NoAnchorEdge)?;
        self.splice_node(&anchor_id, new_id, kind)
    }

    pub fn insert_node_on_edge(
        &mut self,
        edge_id: &str,
        new_id: &str,
        kind: GraphNodeKind,
    ) -> Result<String, GraphEditError> {
        self.guard_edge(edge_id)?;
        self.splice_node(edge_id, new_id, kind)
    }

    pub fn insert_split_join_on_edge(
        &mut self,
        edge_id: &str,
        split_id: &str,
        first_id: &str,
        second_id: &str,
        join_id: &str,
    ) -> Result<String, GraphEditError> {
        self.guard_edge(edge_id)?;
        let anchor = self
            .document
            .edge(edge_id)
            .cloned()
            .ok_or_else(|| GraphEditError::UnknownEdge(edge_id.to_owned()))?;
        if anchor.kind != GraphEdgeKind::Next {
            return Err(GraphEditError::NoAnchorEdge);
        }
        let (from_x, from_y) = self
            .document
            .node(&anchor.from)
            .map(|node| (node.x, node.y))
            .unwrap_or((500, 500));
        let (to_x, to_y) = self
            .document
            .node(&anchor.to)
            .map(|node| (node.x, node.y))
            .unwrap_or((500, 500));
        let split_x = from_x.saturating_add(to_x) / 2;
        let split_y = from_y.saturating_add(to_y) / 2;
        let join_x = from_x.saturating_mul(3).saturating_add(to_x) / 4;
        let join_y = from_y.saturating_mul(3).saturating_add(to_y) / 4;
        let branch_x = split_x.saturating_add(join_x) / 2;
        let order = self
            .document
            .nodes
            .iter()
            .map(|node| node.order)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let mut candidate = self.document.clone();
        candidate.edges.retain(|edge| edge.id != anchor.id);
        candidate.nodes.push(GraphNodeView {
            id: split_id.to_owned(),
            kind: GraphNodeKind::Split,
            label: None,
            config: Some(format!("{{\"join\":{}}}", json_string(join_id))),
            order,
            x: split_x,
            y: split_y,
        });
        candidate.nodes.push(GraphNodeView {
            id: first_id.to_owned(),
            kind: GraphNodeKind::Task,
            label: None,
            config: None,
            order: order.saturating_add(1),
            x: branch_x,
            y: split_y.saturating_sub(100),
        });
        candidate.nodes.push(GraphNodeView {
            id: second_id.to_owned(),
            kind: GraphNodeKind::Task,
            label: None,
            config: None,
            order: order.saturating_add(2),
            x: branch_x,
            y: split_y.saturating_add(100).min(GRAPH_CANVAS_MAX),
        });
        candidate.nodes.push(GraphNodeView {
            id: join_id.to_owned(),
            kind: GraphNodeKind::Join,
            label: None,
            config: None,
            order: order.saturating_add(3),
            x: join_x,
            y: join_y,
        });
        let links = [
            (anchor.from.clone(), split_id.to_owned()),
            (split_id.to_owned(), first_id.to_owned()),
            (split_id.to_owned(), second_id.to_owned()),
            (first_id.to_owned(), join_id.to_owned()),
            (second_id.to_owned(), join_id.to_owned()),
            (join_id.to_owned(), anchor.to.clone()),
        ];
        for (from, to) in links {
            let edge_id = free_edge_id(&candidate.edges);
            candidate
                .edges
                .push(GraphEdgeView::new(edge_id, from, to, GraphEdgeKind::Next));
        }
        self.apply(candidate)?;
        self.selected_node = Some(split_id.to_owned());
        self.selected_edge = None;
        Ok(split_id.to_owned())
    }

    pub fn insert_split_join_on_selected_edge(&mut self) -> Result<String, GraphEditError> {
        self.guard_edit()?;
        let edge_id = self
            .selected_edge
            .clone()
            .ok_or(GraphEditError::NoAnchorEdge)?;
        let ids = free_node_ids(&self.document.nodes, 4);
        self.insert_split_join_on_edge(&edge_id, &ids[0], &ids[1], &ids[2], &ids[3])
    }

    pub fn rename_node(&mut self, id: &str, label: Option<&str>) -> Result<bool, GraphEditError> {
        self.guard_node(id)?;
        let mut candidate = self.document.clone();
        if let Some(node) = candidate.nodes.iter_mut().find(|node| node.id == id) {
            node.label = label.map(|value| value.to_owned());
        }
        self.apply(candidate)
    }

    pub fn remove_node(&mut self, id: &str) -> Result<bool, GraphEditError> {
        self.guard_node(id)?;
        let incoming: Vec<GraphEdgeView> = self
            .document
            .edges
            .iter()
            .filter(|edge| edge.to == id)
            .cloned()
            .collect();
        let outgoing: Vec<GraphEdgeView> = self
            .document
            .edges
            .iter()
            .filter(|edge| edge.from == id)
            .cloned()
            .collect();
        let mut candidate = self.document.clone();
        candidate.nodes.retain(|node| node.id != id);
        candidate
            .edges
            .retain(|edge| edge.from != id && edge.to != id);
        for incoming_edge in &incoming {
            for outgoing_edge in &outgoing {
                push_shortcut(
                    &mut candidate.edges,
                    &incoming_edge.from,
                    &outgoing_edge.to,
                    outgoing_edge.kind,
                );
            }
        }
        if !self.apply(candidate)? {
            return Ok(false);
        }
        if self.selected_node.is_none()
            && self.selected_edge.is_none()
            && self.link_source.is_none()
        {
            for neighbor in incoming
                .iter()
                .map(|edge| &edge.from)
                .chain(outgoing.iter().map(|edge| &edge.to))
            {
                if self.document.node(neighbor).is_some() {
                    self.selected_node = Some(neighbor.clone());
                    self.selected_edge = None;
                    break;
                }
            }
        }
        Ok(true)
    }

    fn splice_node(
        &mut self,
        anchor_edge_id: &str,
        new_id: &str,
        kind: GraphNodeKind,
    ) -> Result<String, GraphEditError> {
        self.guard_edit()?;
        let anchor = self
            .document
            .edge(anchor_edge_id)
            .cloned()
            .ok_or_else(|| GraphEditError::UnknownEdge(anchor_edge_id.to_owned()))?;
        let (from_x, from_y) = self
            .document
            .node(&anchor.from)
            .map(|node| (node.x, node.y))
            .unwrap_or((500, 500));
        let (to_x, to_y) = self
            .document
            .node(&anchor.to)
            .map(|node| (node.x, node.y))
            .unwrap_or((500, 500));
        let order = self
            .document
            .nodes
            .iter()
            .map(|node| node.order)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let mut candidate = self.document.clone();
        candidate.edges.retain(|edge| edge.id != anchor.id);
        candidate.nodes.push(GraphNodeView {
            id: new_id.to_owned(),
            kind,
            label: None,
            config: default_config(kind),
            order,
            x: (from_x + to_x) / 2,
            y: (from_y + to_y) / 2,
        });
        let first = free_edge_id(&candidate.edges);
        candidate.edges.push(GraphEdgeView::new(
            first,
            anchor.from.clone(),
            new_id,
            anchor.kind,
        ));
        let second = free_edge_id(&candidate.edges);
        candidate.edges.push(GraphEdgeView::new(
            second,
            new_id,
            anchor.to.clone(),
            GraphEdgeKind::Next,
        ));
        self.apply(candidate)?;
        self.selected_node = Some(new_id.to_owned());
        self.selected_edge = None;
        Ok(new_id.to_owned())
    }

    pub fn accept(&mut self) -> bool {
        if self.pending.take().is_some() {
            self.base = self.document.clone();
            self.error = None;
            true
        } else {
            false
        }
    }

    pub fn reject(&mut self, reason: GraphValidationError) -> bool {
        if self.pending.is_none() {
            return false;
        }
        self.error = Some(reason);
        self.rollback()
    }

    pub fn rollback(&mut self) -> bool {
        let Some(before) = self.pending.take() else {
            return false;
        };
        self.document = before;
        self.undo.pop();
        self.prune_selection();
        true
    }

    pub fn undo(&mut self) -> bool {
        if !self.can_edit {
            return false;
        }
        if self.pending.is_some() {
            return self.rollback();
        }
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.document.clone());
        self.document = prev;
        self.error = None;
        self.prune_selection();
        true
    }

    pub fn redo(&mut self) -> bool {
        if !self.can_edit {
            return false;
        }
        if self.pending.is_some() {
            return false;
        }
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.push_undo(self.document.clone());
        self.document = next;
        self.error = None;
        self.prune_selection();
        true
    }

    pub fn revert(&mut self) -> bool {
        let changed = self.is_dirty() || self.pending.is_some();
        self.document = self.base.clone();
        self.undo.clear();
        self.redo.clear();
        self.pending = None;
        self.error = None;
        self.link_source = None;
        self.prune_selection();
        changed
    }

    fn guard_edit(&self) -> Result<(), GraphEditError> {
        if !self.can_edit {
            return Err(GraphEditError::Locked);
        }
        if self.pending.is_some() {
            return Err(GraphEditError::Pending);
        }
        Ok(())
    }

    fn guard_node(&self, id: &str) -> Result<(), GraphEditError> {
        self.guard_edit()?;
        if self.document.node(id).is_none() {
            return Err(GraphEditError::UnknownNode(id.to_owned()));
        }
        Ok(())
    }

    fn guard_edge(&self, id: &str) -> Result<(), GraphEditError> {
        self.guard_edit()?;
        if self.document.edge(id).is_none() {
            return Err(GraphEditError::UnknownEdge(id.to_owned()));
        }
        Ok(())
    }

    fn apply(&mut self, candidate: GraphDocumentView) -> Result<bool, GraphEditError> {
        if candidate == self.document {
            return Ok(false);
        }
        if let Err(error) = candidate.validate() {
            self.error = Some(error.clone());
            return Err(GraphEditError::Rejected(error));
        }
        self.push_undo(self.document.clone());
        self.redo.clear();
        self.pending = Some(std::mem::replace(&mut self.document, candidate));
        self.error = None;
        self.prune_selection();
        Ok(true)
    }

    fn push_undo(&mut self, snapshot: GraphDocumentView) {
        self.undo.push(snapshot);
        if self.undo.len() > GRAPH_MAX_HISTORY {
            self.undo.remove(0);
        }
    }

    fn prune_selection(&mut self) {
        if let Some(id) = self.selected_node.clone() {
            if self.document.node(&id).is_none() {
                self.selected_node = None;
            }
        }
        if let Some(id) = self.selected_edge.clone() {
            if self.document.edge(&id).is_none() {
                self.selected_edge = None;
            }
        }
        if let Some(id) = self.link_source.clone() {
            if self.document.node(&id).is_none() {
                self.link_source = None;
            }
        }
    }

    fn next_edge_id(&self) -> String {
        free_edge_id(&self.document.edges)
    }
}

fn free_edge_id(edges: &[GraphEdgeView]) -> String {
    let mut number = 1usize;
    loop {
        let candidate = format!("edge-{number}");
        if edges.iter().all(|edge| edge.id != candidate) {
            return candidate;
        }
        number += 1;
    }
}

fn free_node_ids(nodes: &[GraphNodeView], count: usize) -> Vec<String> {
    let mut found = Vec::new();
    let mut number = 1usize;
    while found.len() < count {
        let candidate = format!("node-{number}");
        if nodes.iter().all(|node| node.id != candidate) && !found.contains(&candidate) {
            found.push(candidate);
        }
        number += 1;
    }
    found
}

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            character if character.is_control() => {
                out.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => out.push(character),
        }
    }
    out.push('"');
    out
}

fn default_config(kind: GraphNodeKind) -> Option<String> {
    match kind {
        GraphNodeKind::Condition | GraphNodeKind::Loop | GraphNodeKind::Split => {
            Some("{}".to_owned())
        }
        _ => None,
    }
}

fn push_shortcut(edges: &mut Vec<GraphEdgeView>, from: &str, to: &str, kind: GraphEdgeKind) {
    if from == to {
        return;
    }
    if edges
        .iter()
        .any(|edge| edge.from == from && edge.to == to && edge.kind == kind)
    {
        return;
    }
    let edge_id = free_edge_id(edges);
    edges.push(GraphEdgeView::new(edge_id, from, to, kind));
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum GraphShortcut {
    Undo,
    Redo,
    Delete,
}

fn shortcut_action(key: &Key, modifiers: Modifiers) -> Option<GraphShortcut> {
    let command = modifiers.contains(Modifiers::CONTROL) || modifiers.contains(Modifiers::META);
    match key {
        Key::Named(NamedKey::Delete | NamedKey::Backspace) if !command => {
            Some(GraphShortcut::Delete)
        }
        Key::Character(character) if command => {
            let lowered = character.to_lowercase();
            if lowered == "z" {
                if modifiers.contains(Modifiers::SHIFT) {
                    Some(GraphShortcut::Redo)
                } else {
                    Some(GraphShortcut::Undo)
                }
            } else if lowered == "y" {
                Some(GraphShortcut::Redo)
            } else {
                None
            }
        }
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
struct GraphDrag {
    id: String,
    pointer_id: i32,
    last_x: f64,
    last_y: f64,
    x: f64,
    y: f64,
    canvas_px: f64,
}

impl GraphDrag {
    fn apply_move(&mut self, client_x: f64, client_y: f64) {
        let next = clamped_drag_point(
            (self.x, self.y),
            (client_x - self.last_x, client_y - self.last_y),
            self.canvas_px,
        );
        self.x = next.0;
        self.y = next.1;
        self.last_x = client_x;
        self.last_y = client_y;
    }

    fn point(&self) -> (u32, u32) {
        (canvas_unit(self.x), canvas_unit(self.y))
    }
}

fn drag_button_ok(trigger: Option<MouseButton>, is_primary: bool) -> bool {
    is_primary && matches!(trigger, None | Some(MouseButton::Primary))
}

fn move_drag_for_pointer(drag: &mut Option<GraphDrag>, pointer_id: i32, x: f64, y: f64) -> bool {
    match drag.as_mut() {
        Some(session) if session.pointer_id == pointer_id => {
            session.apply_move(x, y);
            true
        }
        _ => false,
    }
}

fn take_drag_for_pointer(drag: &mut Option<GraphDrag>, pointer_id: i32) -> Option<GraphDrag> {
    match drag.as_ref() {
        Some(session) if session.pointer_id == pointer_id => drag.take(),
        _ => None,
    }
}

fn canvas_unit(value: f64) -> u32 {
    if !value.is_finite() {
        return 0;
    }
    value.round().clamp(0.0, f64::from(GRAPH_CANVAS_MAX)) as u32
}

fn clamped_drag_point(current: (f64, f64), delta: (f64, f64), canvas_px: f64) -> (f64, f64) {
    if !canvas_px.is_finite() || canvas_px <= 0.0 {
        return current;
    }
    let scale = f64::from(GRAPH_CANVAS_MAX) / canvas_px;
    let move_axis = |value: f64, step: f64| {
        if !value.is_finite() {
            return 0.0;
        }
        if !step.is_finite() {
            return value.clamp(0.0, f64::from(GRAPH_CANVAS_MAX));
        }
        (value + step * scale).clamp(0.0, f64::from(GRAPH_CANVAS_MAX))
    };
    (move_axis(current.0, delta.0), move_axis(current.1, delta.1))
}

static NEXT_SCOPE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_scope() -> u64 {
    NEXT_SCOPE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

type FocusCell = std::rc::Rc<std::cell::Cell<u64>>;

type FocusGen = Signal<FocusCell>;

type Mounts = Signal<FocusMounts>;

#[derive(Default)]
struct FocusMounts {
    mounted: HashMap<String, std::rc::Rc<dioxus::html::MountedData>>,
    pending: Option<(String, FocusCell, u64)>,
    canvas: Option<std::rc::Rc<dioxus::html::MountedData>>,
    svg: Option<std::rc::Rc<dioxus::html::MountedData>>,
}

#[cfg(target_arch = "wasm32")]
fn esc_id(id: &str) -> String {
    let mut out = String::with_capacity(id.len() + 1);
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || !ch.is_ascii() {
            out.push(ch);
        } else {
            out.push('\\');
            out.push(ch);
        }
    }
    out
}

#[cfg(target_arch = "wasm32")]
fn scoped_el(scope: u64, id: &str) -> Option<web_sys::Element> {
    let root = web_sys::window()?
        .document()?
        .get_element_by_id(&format!("graph-editor-root-{scope}"))?;
    root.query_selector(&format!("#{}", esc_id(id))).ok().flatten()
}

#[cfg(target_arch = "wasm32")]
fn focus_id(scope: u64, id: &str) {
    use web_sys::wasm_bindgen::JsCast;
    if let Some(el) = scoped_el(scope, id) {
        if !el.has_attribute("disabled") {
            if let Ok(el) = el.dyn_into::<web_sys::HtmlElement>() {
                let _ = el.focus();
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_id(_scope: u64, _id: &str) {}

#[cfg(target_arch = "wasm32")]
fn restore_focus(cell: FocusCell, stamp: u64, scope: u64, id: &str) {
    if cell.get() != stamp {
        return;
    }
    let lost = match web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.active_element())
    {
        None => true,
        Some(active) => {
            let tag = active.tag_name();
            tag.eq_ignore_ascii_case("body") || tag.eq_ignore_ascii_case("html")
        }
    };
    if lost {
        focus_id(scope, id);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn restore_focus(cell: FocusCell, stamp: u64, mounts: Mounts, id: &str) {
    if cell.get() == stamp {
        focus_mount(mounts, cell, stamp, id);
    }
}

#[cfg(target_arch = "wasm32")]
fn canvas_width_px(scope: u64) -> f64 {
    use web_sys::wasm_bindgen::JsCast;
    let Some(el) = scoped_el(scope, "graph-editor-canvas") else {
        return 0.0;
    };
    el.dyn_into::<web_sys::HtmlElement>()
        .map(|el| f64::from(el.client_width()))
        .unwrap_or(0.0)
}

#[cfg(not(target_arch = "wasm32"))]
fn canvas_width_px(_scope: u64) -> f64 {
    0.0
}

#[cfg(not(target_arch = "wasm32"))]
fn measure_canvas(evt: dioxus::html::MountedEvent, mut measured: Signal<f64>, mut mounts: Mounts) {
    let data = evt.data();
    mounts.write().canvas = Some(data.clone());
    dioxus::dioxus_vdom::spawn_forever(async move {
        if let Ok(rect) = data.get_client_rect().await {
            if rect.size.width.is_finite() && rect.size.width > 0.0 {
                measured.set(rect.size.width);
            }
        }
    });
}

#[cfg(target_arch = "wasm32")]
fn measure_canvas(_evt: dioxus::html::MountedEvent, _measured: Signal<f64>, _mounts: Mounts) {}

#[cfg(not(target_arch = "wasm32"))]
fn fresh_rect(data: &std::rc::Rc<dioxus::html::MountedData>) -> Option<(f64, f64)> {
    use std::future::Future as _;
    let mut fut = data.get_client_rect();
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(&waker);
    if let std::task::Poll::Ready(Ok(rect)) = std::pin::pin!(fut).poll(&mut cx) {
        if rect.origin.x.is_finite() && rect.size.width.is_finite() {
            return Some((rect.origin.x, rect.size.width));
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn fresh_canvas_px(mounts: Mounts, state: Signal<GraphEditorState>) -> f64 {
    let tiles: Vec<(f64, std::rc::Rc<dioxus::html::MountedData>)> = {
        let snapshot = state.read();
        let guard = mounts.peek();
        snapshot
            .document()
            .nodes
            .iter()
            .filter_map(|node| {
                guard
                    .mounted
                    .get(&format!("graph-node-{}", node.id))
                    .map(|data| (f64::from(node.x), data.clone()))
            })
            .collect()
    };
    let mut lo: Option<(f64, f64)> = None;
    let mut hi: Option<(f64, f64)> = None;
    for (doc_x, data) in &tiles {
        if let Some((anchor_x, _)) = fresh_rect(data) {
            if lo.is_none_or(|(x, _)| *doc_x < x) {
                lo = Some((*doc_x, anchor_x));
            }
            if hi.is_none_or(|(x, _)| *doc_x > x) {
                hi = Some((*doc_x, anchor_x));
            }
        }
    }
    if let (Some((x0, a0)), Some((x1, a1))) = (lo, hi) {
        if x1 > x0 {
            let width = (a1 - a0) * f64::from(GRAPH_CANVAS_MAX) / (x1 - x0);
            if width.is_finite() && width > 0.0 {
                return width;
            }
        }
    }
    let (svg, canvas) = {
        let guard = mounts.peek();
        (guard.svg.clone(), guard.canvas.clone())
    };
    for data in [svg, canvas].into_iter().flatten() {
        if let Some((_, width)) = fresh_rect(&data) {
            if width > 0.0 {
                return width;
            }
        }
    }
    0.0
}

#[cfg(target_arch = "wasm32")]
fn fresh_canvas_px(_mounts: Mounts, _state: Signal<GraphEditorState>) -> f64 {
    0.0
}

fn register_svg_mount(mut mounts: Mounts, evt: dioxus::html::MountedEvent) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        mounts.write().svg = Some(evt.data());
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (&mut mounts, evt);
}

#[cfg(target_arch = "wasm32")]
fn capture_pointer(scope: u64, id: &str, pointer_id: i32) {
    if let Some(el) = scoped_el(scope, id) {
        let _ = el.set_pointer_capture(pointer_id);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn capture_pointer(_scope: u64, _id: &str, _pointer_id: i32) {}

#[cfg(not(target_arch = "wasm32"))]
fn evict_mount(
    mounts: &mut FocusMounts,
    id: &str,
    data: &std::rc::Rc<dioxus::html::MountedData>,
) -> bool {
    match mounts.mounted.get(id) {
        Some(current) if std::rc::Rc::ptr_eq(current, data) => {
            mounts.mounted.remove(id);
            true
        }
        _ => false,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn forget_focus_mounts(mounts: &mut FocusMounts, ids: &[&str]) {
    for id in ids {
        mounts.mounted.remove(*id);
    }
    if mounts
        .pending
        .as_ref()
        .is_some_and(|(pending, _, _)| ids.contains(&pending.as_str()))
    {
        mounts.pending = None;
    }
}

fn forget_mount(mut mounts: Mounts, id: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    forget_focus_mounts(&mut mounts.write(), &[id]);
    #[cfg(target_arch = "wasm32")]
    let _ = (&mut mounts, id);
}

fn register_focus_mount(mut mounts: Mounts, id: &str, evt: dioxus::html::MountedEvent) {
    #[cfg(target_arch = "wasm32")]
    let _ = (&mut mounts, id, evt);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let data = evt.data();
        let take = {
            let mut guard = mounts.write();
            guard.mounted.insert(id.to_owned(), data.clone());
            let hit = guard
                .pending
                .as_ref()
                .is_some_and(|(pending, _, _)| pending.as_str() == id);
            if hit {
                guard.pending.take().map(|(_, cell, stamp)| (cell, stamp))
            } else {
                None
            }
        };
        if let Some((cell, stamp)) = take {
            let owned = id.to_owned();
            dioxus::dioxus_vdom::spawn_forever(async move {
                if cell.get() != stamp {
                    return;
                }
                if data.set_focus(true).await.is_err() {
                    let mut guard = mounts.write();
                    evict_mount(&mut guard, &owned, &data);
                }
            });
        }
    }
}

fn focus_mount(mut mounts: Mounts, cell: FocusCell, stamp: u64, id: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let hit = {
            let mut guard = mounts.write();
            let hit = guard.mounted.get(id).cloned();
            if hit.is_some() {
                if guard
                    .pending
                    .as_ref()
                    .is_some_and(|(pending, _, _)| pending.as_str() == id)
                {
                    guard.pending = None;
                }
            } else {
                guard.pending = Some((id.to_owned(), cell.clone(), stamp));
            }
            hit
        };
        if let Some(data) = hit {
            let owned = id.to_owned();
            dioxus::dioxus_vdom::spawn_forever(async move {
                if cell.get() != stamp {
                    return;
                }
                if data.set_focus(true).await.is_err() {
                    let mut guard = mounts.write();
                    if evict_mount(&mut guard, &owned, &data) && cell.get() == stamp {
                        guard.pending = Some((owned, cell.clone(), stamp));
                    }
                }
            });
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (&mut mounts, cell, stamp, id);
    }
}

fn focus_stamp(fgen: FocusGen) -> (FocusCell, u64) {
    let cell = fgen.peek().clone();
    let stamp = cell.get().wrapping_add(1);
    cell.set(stamp);
    (cell, stamp)
}

fn focus_now(fgen: FocusGen, mounts: Mounts, scope: u64, id: &str) {
    let (cell, stamp) = focus_stamp(fgen);
    focus_id(scope, id);
    focus_mount(mounts, cell, stamp, id);
}

fn selected_focus_id(state: &GraphEditorState) -> Option<String> {
    if let Some(id) = state.selected_node() {
        Some(format!("graph-node-{id}"))
    } else {
        state.selected_edge().map(|id| format!("graph-edge-{id}"))
    }
}

fn focus_selected(state: Signal<GraphEditorState>, fgen: FocusGen, mounts: Mounts, scope: u64) {
    let target = selected_focus_id(&state.read());
    let (cell, stamp) = focus_stamp(fgen);
    if let Some(id) = target {
        focus_id(scope, &id);
        focus_mount(mounts, cell, stamp, &id);
    }
}

fn queue_focus(fgen: FocusGen, mounts: Mounts, scope: u64, target: Option<String>) {
    let Some(id) = target else {
        focus_stamp(fgen);
        return;
    };
    let (cell, stamp) = focus_stamp(fgen);
    focus_id(scope, &id);
    focus_mount(mounts, cell.clone(), stamp, &id);
    #[cfg(target_arch = "wasm32")]
    dioxus::dioxus_vdom::queue_effect(move || restore_focus(cell, stamp, scope, &id));
    #[cfg(not(target_arch = "wasm32"))]
    dioxus::dioxus_vdom::queue_effect(move || restore_focus(cell, stamp, mounts, &id));
}

fn retain_selected_focus(state: Signal<GraphEditorState>, fgen: FocusGen, mounts: Mounts, scope: u64) {
    let target = selected_focus_id(&state.read());
    queue_focus(fgen, mounts, scope, target);
}

fn acted_focus_target(state: &GraphEditorState, acted_id: &str) -> Option<String> {
    if state.document().node(acted_id).is_some() {
        Some(format!("graph-node-{acted_id}"))
    } else if let Some(id) = state.selected_node() {
        Some(format!("graph-node-{id}"))
    } else {
        state.selected_edge().map(|id| format!("graph-edge-{id}"))
    }
}

fn retain_tile_focus(state: Signal<GraphEditorState>, fgen: FocusGen, mounts: Mounts, scope: u64, acted_id: &str) {
    let target = {
        let snapshot = state.read();
        acted_focus_target(&snapshot, acted_id)
    };
    queue_focus(fgen, mounts, scope, target);
}

fn set_node_orders(document: &mut GraphDocumentView, ids: &[String]) {
    for (position, id) in ids.iter().enumerate() {
        if let Some(node) = document.nodes.iter_mut().find(|node| &node.id == id) {
            node.order = u32::try_from(position).unwrap_or(u32::MAX);
        }
    }
}

fn emit(on_change: &Option<EventHandler<GraphDocumentView>>, state: Signal<GraphEditorState>) {
    if let Some(handler) = on_change {
        handler.call(state.read().document().clone());
    }
}

fn node_name(node: &GraphNodeView) -> String {
    node.label.clone().unwrap_or_else(|| node.id.clone())
}

#[allow(clippy::too_many_arguments)]
fn node_tile(
    node: GraphNodeView,
    style: &str,
    mut state: Signal<GraphEditorState>,
    mut xy_drag: Signal<Option<GraphDrag>>,
    focus_gen: FocusGen,
    mounts: Mounts,
    measured_canvas: Signal<f64>,
    scope: u64,
    on_change: Option<EventHandler<GraphDocumentView>>,
) -> Element {
    let wid = node.id.clone();
    let name = node_name(&node);
    let snapshot = state.read();
    let editable = snapshot.can_edit();
    let busy = snapshot.has_pending();
    let preview_width = snapshot.width();
    let is_source = snapshot.link_source() == Some(wid.as_str());
    let is_selected = snapshot.selected_node() == Some(wid.as_str());
    drop(snapshot);
    let is_drag = xy_drag
        .read()
        .as_ref()
        .is_some_and(|session| session.id == wid);
    let on_canvas = !style.is_empty();
    let full_style = format!("{style}touch-action:none;");
    let mut tile_class = "graph-editor-node".to_owned();
    if is_selected {
        tile_class.push_str(" graph-editor-node-selected");
    }
    if is_source {
        tile_class.push_str(" graph-editor-node-source");
    }
    if is_drag {
        tile_class.push_str(" graph-editor-node-drag");
    }
    let aria = if is_source {
        format!("{name}, {}, link source", node.kind.label())
    } else if is_selected {
        format!("{name}, {}, selected", node.kind.label())
    } else {
        format!("{name}, {}", node.kind.label())
    };
    let down_id = wid.clone();
    let click_id = wid.clone();
    let key_id = wid.clone();
    let link_id = wid.clone();
    let remove_id = wid.clone();
    let up_change = on_change.clone();
    let click_change = on_change.clone();
    let key_change = on_change.clone();
    let link_change = on_change.clone();
    let remove_change = on_change.clone();
    let mount_id = format!("graph-node-{wid}");
    let link_label = if is_source {
        format!("Cancel link from {wid}")
    } else {
        format!("Link from {wid}")
    };
    let link_text = if is_source { "Cancel link" } else { "Link" };
    let link_pressed = if is_source { "true" } else { "false" };
    rsx! {
        div {
            key: "{wid}",
            id: "graph-node-{wid}",
            class: "{tile_class}",
            style: "{full_style}",
            tabindex: "0",
            aria_label: "{aria}",
            onmounted: move |evt| register_focus_mount(mounts, &mount_id, evt),
            onpointerdown: move |evt| {
                if !on_canvas || !drag_button_ok(evt.trigger_button(), evt.is_primary()) {
                    return;
                }
                if xy_drag.peek().is_some() {
                    return;
                }
                let (editable_now, busy_now, armed) = {
                    let snapshot = state.read();
                    (
                        snapshot.can_edit(),
                        snapshot.has_pending(),
                        snapshot.link_source().is_some(),
                    )
                };
                if !editable_now || busy_now || armed {
                    return;
                }
                state.write().select_node(&down_id);
                let client = evt.client_coordinates();
                let mut canvas_px = canvas_width_px(scope);
                if canvas_px <= 0.0 {
                    canvas_px = fresh_canvas_px(mounts, state);
                }
                if canvas_px <= 0.0 {
                    canvas_px = *measured_canvas.peek();
                }
                if canvas_px <= 0.0 {
                    canvas_px = f64::from(preview_width);
                }
                let (node_x, node_y) = state
                    .read()
                    .document()
                    .node(&down_id)
                    .map(|node| (node.x, node.y))
                    .unwrap_or((500, 500));
                capture_pointer(scope, &format!("graph-node-{down_id}"), evt.pointer_id());
                xy_drag.set(Some(GraphDrag {
                    id: down_id.clone(),
                    pointer_id: evt.pointer_id(),
                    last_x: client.x,
                    last_y: client.y,
                    x: f64::from(node_x),
                    y: f64::from(node_y),
                    canvas_px,
                }));
            },
            onpointermove: move |evt| {
                let client = evt.client_coordinates();
                let mut session = { xy_drag.read().clone() };
                if move_drag_for_pointer(&mut session, evt.pointer_id(), client.x, client.y) {
                    xy_drag.set(session);
                }
            },
            onpointerup: move |evt| {
                let mut session = { xy_drag.read().clone() };
                if let Some(finished) = take_drag_for_pointer(&mut session, evt.pointer_id()) {
                    xy_drag.set(None);
                    let (target_x, target_y) = finished.point();
                    let changed = {
                        let mut editor = state.write();
                        matches!(editor.move_node_xy(&finished.id, target_x, target_y), Ok(true))
                    };
                    if changed {
                        emit(&up_change, state);
                    }
                    focus_now(focus_gen, mounts, scope, &format!("graph-node-{}", finished.id));
                }
            },
            onpointercancel: move |evt| {
                let mut session = { xy_drag.read().clone() };
                if take_drag_for_pointer(&mut session, evt.pointer_id()).is_some() {
                    xy_drag.set(None);
                }
            },
            onlostpointercapture: move |evt| {
                let mut session = { xy_drag.read().clone() };
                if take_drag_for_pointer(&mut session, evt.pointer_id()).is_some() {
                    xy_drag.set(None);
                }
            },
            onclick: move |_| {
                let armed = state.read().link_source().map(|source| source.to_owned());
                match armed {
                    Some(source) if source != click_id => {
                        let connected = {
                            let mut editor = state.write();
                            editor.complete_link(&click_id, GraphEdgeKind::Next).is_ok()
                        };
                        if connected {
                            emit(&click_change, state);
                        }
                    }
                    _ => {
                        state.write().select_node(&click_id);
                    }
                }
                focus_now(focus_gen, mounts, scope, &format!("graph-node-{click_id}"));
            },
            onkeydown: move |evt| {
                if let Some(action) = shortcut_action(&evt.key(), evt.modifiers()) {
                    evt.prevent_default();
                    evt.stop_propagation();
                    match action {
                        GraphShortcut::Undo => {
                            let changed = state.write().undo();
                            if changed {
                                emit(&key_change, state);
                                retain_tile_focus(state, focus_gen, mounts, scope, &key_id);
                            }
                        }
                        GraphShortcut::Redo => {
                            let changed = state.write().redo();
                            if changed {
                                emit(&key_change, state);
                                retain_tile_focus(state, focus_gen, mounts, scope, &key_id);
                            }
                        }
                        GraphShortcut::Delete => {
                            let changed = {
                                let mut editor = state.write();
                                matches!(editor.remove_node(&key_id), Ok(true))
                            };
                            if changed {
                                emit(&key_change, state);
                                forget_mount(mounts, &format!("graph-node-{key_id}"));
                                retain_tile_focus(state, focus_gen, mounts, scope, &key_id);
                            }
                        }
                    }
                    return;
                }
                if evt.key() == Key::Named(NamedKey::Enter) {
                    evt.prevent_default();
                    let armed = state.read().link_source().map(|source| source.to_owned());
                    let changed = {
                        let mut editor = state.write();
                        match armed {
                            Some(source) if source != key_id => {
                                editor.complete_link(&key_id, GraphEdgeKind::Next).is_ok()
                            }
                            _ => matches!(editor.begin_link(&key_id), Ok(true)),
                        }
                    };
                    if changed {
                        emit(&key_change, state);
                        retain_tile_focus(state, focus_gen, mounts, scope, &key_id);
                    }
                } else if evt.key() == Key::Named(NamedKey::Escape) {
                    evt.prevent_default();
                    xy_drag.set(None);
                    {
                        let mut editor = state.write();
                        if !editor.cancel_link() {
                            editor.deselect();
                        }
                    }
                    retain_tile_focus(state, focus_gen, mounts, scope, &key_id);
                } else if let Some(dir) = key_dir(&evt.key()) {
                    evt.prevent_default();
                    let changed = {
                        let mut editor = state.write();
                        matches!(editor.move_node_by(&key_id, dir), Ok(true))
                    };
                    if changed {
                        emit(&key_change, state);
                        retain_tile_focus(state, focus_gen, mounts, scope, &key_id);
                    }
                }
            },
            span { class: "graph-editor-node-name", "{name}" }
            span { class: "fx-muted", "{node.kind.label()}" }
            if editable {
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{link_label}",
                    aria_pressed: "{link_pressed}",
                    disabled: busy,
                    onpointerdown: move |evt| {
                        evt.stop_propagation();
                    },
                    onclick: move |_| {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.begin_link(&link_id), Ok(true))
                        };
                        if changed {
                            emit(&link_change, state);
                        }
                    },
                    "{link_text}"
                }
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "Remove {wid}",
                    disabled: busy,
                    onpointerdown: move |evt| {
                        evt.stop_propagation();
                    },
                    onclick: move |_| {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.remove_node(&remove_id), Ok(true))
                        };
                        if changed {
                            emit(&remove_change, state);
                            forget_mount(mounts, &format!("graph-node-{remove_id}"));
                            focus_selected(state, focus_gen, mounts, scope);
                        }
                    },
                    "Remove"
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn order_row(
    node: GraphNodeView,
    position: usize,
    last: usize,
    mut state: Signal<GraphEditorState>,
    mut drag: Signal<Option<String>>,
    focus_gen: FocusGen,
    mounts: Mounts,
    scope: u64,
    on_change: Option<EventHandler<GraphDocumentView>>,
) -> Element {
    let wid = node.id.clone();
    let name = node_name(&node);
    let snapshot = state.read();
    let editable = snapshot.can_edit();
    let busy = snapshot.has_pending();
    let is_selected = snapshot.selected_node() == Some(wid.as_str());
    drop(snapshot);
    let drag_attr = if editable && !busy { "true" } else { "false" };
    let row_class = if is_selected {
        "graph-editor-order-row graph-editor-order-row-selected"
    } else {
        "graph-editor-order-row"
    };
    let start_id = wid.clone();
    let drop_id = wid.clone();
    let early_id = wid.clone();
    let late_id = wid.clone();
    let remove_id = wid.clone();
    let drop_change = on_change.clone();
    let earlier = on_change.clone();
    let later = on_change.clone();
    let remove_change = on_change.clone();
    let earlier_label = format!("Move {wid} earlier");
    let later_label = format!("Move {wid} later");
    let handle_label = format!("Drag {wid} to reorder");
    rsx! {
        div {
            key: "order-{wid}",
            class: "{row_class}",
            ondrop: move |_| {
                let source = drag.read().clone();
                drag.set(None);
                if let Some(source) = source {
                    if source != drop_id {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.drag_to(&source, position), Ok(true))
                        };
                        if changed {
                            emit(&drop_change, state);
                        }
                    }
                }
            },
            div {
                class: "graph-editor-drag-handle",
                draggable: "{drag_attr}",
                aria_label: "{handle_label}",
                ondragstart: move |_| {
                    drag.set(Some(start_id.clone()));
                },
                ondragend: move |_| {
                    drag.set(None);
                },
                "Drag"
            }
            span { class: "graph-editor-node-name", "{name}" }
            span { class: "fx-muted", "{node.kind.label()}" }
            if editable {
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{earlier_label}",
                    disabled: position == 0 || busy,
                    onclick: move |_| {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.move_node_by(&early_id, MoveDir::Earlier), Ok(true))
                        };
                        if changed {
                            emit(&earlier, state);
                        }
                    },
                    "Earlier"
                }
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{later_label}",
                    disabled: position >= last || busy,
                    onclick: move |_| {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.move_node_by(&late_id, MoveDir::Later), Ok(true))
                        };
                        if changed {
                            emit(&later, state);
                        }
                    },
                    "Later"
                }
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "Remove {wid}",
                    disabled: busy,
                    onclick: move |_| {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.remove_node(&remove_id), Ok(true))
                        };
                        if changed {
                            emit(&remove_change, state);
                            forget_mount(mounts, &format!("graph-node-{remove_id}"));
                            focus_selected(state, focus_gen, mounts, scope);
                        }
                    },
                    "Remove"
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn edge_row(
    edge: GraphEdgeView,
    selected: bool,
    editable: bool,
    busy: bool,
    mut state: Signal<GraphEditorState>,
    focus_gen: FocusGen,
    mounts: Mounts,
    scope: u64,
    on_change: Option<EventHandler<GraphDocumentView>>,
) -> Element {
    let eid = edge.id.clone();
    let row_class = if selected {
        "graph-editor-edge-row graph-editor-edge-row-selected"
    } else {
        "graph-editor-edge-row"
    };
    let select_id = eid.clone();
    let toggle_id = eid.clone();
    let toggle_to = edge.to.clone();
    let toggle_kind = if edge.kind == GraphEdgeKind::Next {
        GraphEdgeKind::Back
    } else {
        GraphEdgeKind::Next
    };
    let remove_id = eid.clone();
    let toggle_change = on_change.clone();
    let remove_change = on_change.clone();
    let select_label = format!("Select connection {} to {}", edge.from, edge.to);
    let toggle_label = if edge.kind == GraphEdgeKind::Next {
        format!("Make connection {} a back connection", eid)
    } else {
        format!("Make connection {} a next connection", eid)
    };
    let toggle_text = if edge.kind == GraphEdgeKind::Next {
        "Make back"
    } else {
        "Make next"
    };
    let mount_id = format!("graph-edge-{eid}");
    let remove_label = format!("Remove connection {} to {}", edge.from, edge.to);
    let pressed = if selected { "true" } else { "false" };
    rsx! {
        div { key: "edge-{eid}", class: "{row_class}",
            button {
                id: "graph-edge-{eid}",
                class: "fx-btn fx-btn-ghost",
                r#type: "button",
                aria_label: "{select_label}",
                aria_pressed: "{pressed}",
                onmounted: move |evt| register_focus_mount(mounts, &mount_id, evt),
                onclick: move |_| {
                    state.write().select_edge(&select_id);
                },
                "{edge.from} to {edge.to} · {edge.kind.label()}"
            }
            if editable {
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{toggle_label}",
                    disabled: busy,
                    onclick: move |_| {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.retarget_edge(&toggle_id, &toggle_to, toggle_kind), Ok(true))
                        };
                        if changed {
                            emit(&toggle_change, state);
                        }
                    },
                    "{toggle_text}"
                }
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{remove_label}",
                    disabled: busy,
                    onclick: move |_| {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.remove_edge(&remove_id), Ok(true))
                        };
                        if changed {
                            emit(&remove_change, state);
                            forget_mount(mounts, &format!("graph-edge-{remove_id}"));
                            focus_selected(state, focus_gen, mounts, scope);
                        }
                    },
                    "Remove"
                }
            }
        }
    }
}

#[component]
pub fn GraphEditor(
    document: GraphDocumentView,
    can_edit: bool,
    preview_width: u32,
    on_change: Option<EventHandler<GraphDocumentView>>,
) -> Element {
    let mut state = use_signal(|| GraphEditorState::new(document.clone(), can_edit, preview_width));
    let mut seen = use_signal(|| (document.clone(), can_edit, preview_width));
    let mut simulating = use_signal(|| false);
    let mut xy_drag = use_signal(|| None::<GraphDrag>);
    let mut reorder_drag = use_signal(|| None::<String>);
    let mut focus_gen: FocusGen = use_signal(|| std::rc::Rc::new(std::cell::Cell::new(0u64)));
    let mut focus_mounts: Mounts = use_signal(|| FocusMounts::default());
    let mut measured_canvas: Signal<f64> = use_signal(|| 0.0f64);
    let scope = use_signal(next_scope);
    let scope_id = *scope.read();
    let props_changed = {
        let prev = seen.peek();
        prev.0 != document || prev.1 != can_edit || prev.2 != preview_width
    };
    if props_changed {
        let prev = seen.peek().clone();
        seen.set((document.clone(), can_edit, preview_width));
        let mut synced = false;
        let mut locked = false;
        {
            let mut current = state.write();
            if prev.0 != document && current.document() != &document {
                current.sync(document.clone());
                synced = true;
            }
            if prev.1 != can_edit {
                current.set_can_edit(can_edit);
                locked = !can_edit;
            }
            if prev.2 != preview_width {
                current.set_width(preview_width);
            }
        }
        if synced || locked {
            simulating.set(false);
            xy_drag.set(None);
            reorder_drag.set(None);
            focus_stamp(focus_gen);
        }
    }
    let mut rename_text = use_signal(String::new);
    let mut rename_synced = use_signal(|| None::<(String, String)>);
    use_effect(move || {
        let pair = {
            let snapshot = state.read();
            snapshot
                .selected_node()
                .and_then(|id| snapshot.document().node(id))
                .map(|node| (node.id.clone(), node.label.clone().unwrap_or_default()))
        };
        match pair {
            Some(pair) => {
                if rename_synced.peek().clone() != Some(pair.clone()) {
                    rename_synced.set(Some(pair.clone()));
                    if rename_text.peek().as_str() != pair.1.as_str() {
                        rename_text.set(pair.1);
                    }
                }
            }
            None => {
                rename_synced.set(None);
                if !rename_text.peek().is_empty() {
                    rename_text.set(String::new());
                }
            }
        }
    });
    let snapshot = state.read();
    let editable = snapshot.can_edit();
    let simulation = (editable && *simulating.read()).then(|| snapshot.document().clone());
    let breakpoint = snapshot.breakpoint();
    let width = snapshot.width();
    let pending = snapshot.has_pending();
    let can_undo = snapshot.can_undo();
    let can_redo = snapshot.can_redo();
    let shown_error = snapshot
        .error()
        .cloned()
        .or_else(|| snapshot.validation().err());
    let link_source = snapshot.link_source().map(|source| source.to_owned());
    let selected_edge = snapshot.selected_edge().map(|edge| edge.to_owned());
    let selected_node_id = snapshot.selected_node().map(|id| id.to_owned());
    let mut nodes = snapshot.document().nodes.clone();
    let edges = snapshot.document().edges.clone();
    drop(snapshot);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut live: HashSet<String> = HashSet::with_capacity(nodes.len() + edges.len());
        for node in &nodes {
            live.insert(format!("graph-node-{}", node.id));
        }
        for edge in &edges {
            live.insert(format!("graph-edge-{}", edge.id));
        }
        let mut guard = focus_mounts.write();
        guard.mounted.retain(|id, _| live.contains(id));
        if guard
            .pending
            .as_ref()
            .is_some_and(|(pending, _, _)| !live.contains(pending))
        {
            guard.pending = None;
        }
    }
    let selected_label = selected_node_id
        .as_ref()
        .and_then(|id| nodes.iter().find(|node| &node.id == id))
        .map(|node| node.label.clone().unwrap_or_default());
    let inspector_text = match (&selected_node_id, &selected_label) {
        (Some(id), Some(label))
            if rename_synced
                .peek()
                .as_ref()
                .is_some_and(|(synced_id, _)| synced_id == id) =>
        {
            rename_text.read().clone()
        }
        (_, Some(label)) => label.clone(),
        _ => String::new(),
    };
    let pair_ready = selected_edge.as_deref().is_some_and(|id| {
        edges
            .iter()
            .any(|edge| edge.id == id && edge.kind == GraphEdgeKind::Next)
    });
    nodes.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
    let last = nodes.len().saturating_sub(1);
    let mut positions: HashMap<String, (u32, u32)> = HashMap::new();
    for node in &nodes {
        positions.insert(node.id.clone(), (node.x, node.y));
    }
    let drag_session = { xy_drag.read().clone() };
    if let Some(session) = drag_session.as_ref() {
        positions.insert(session.id.clone(), session.point());
    }
    let undo_change = on_change.clone();
    let redo_change = on_change.clone();
    let accept_change = on_change.clone();
    let discard_change = on_change.clone();
    let add_change = on_change.clone();
    let add_approval_change = on_change.clone();
    let add_pair_change = on_change.clone();
    let rename_change = on_change.clone();
    let rename_clear_change = on_change.clone();
    let root_undo_change = on_change.clone();
    let root_redo_change = on_change.clone();
    let root_delete_change = on_change.clone();
    let rename_commit_id = selected_node_id.clone();
    let rename_clear_id = selected_node_id.clone();
    let rename_input_id = selected_node_id.clone();
    let rename_enter_id = selected_node_id.clone();
    let rename_bound_text = inspector_text.clone();
    let rename_enter_text = inspector_text.clone();
    let rename_input_label = selected_label.clone();
    let canvas_change = on_change.clone();
    rsx! {
        div {
            class: "graph-editor",
            id: "graph-editor-root-{scope_id}",
            role: "region",
            aria_label: "Graph editor",
            onkeydown: move |evt| {
                match shortcut_action(&evt.key(), evt.modifiers()) {
                    Some(GraphShortcut::Undo) => {
                        evt.prevent_default();
                        let changed = state.write().undo();
                        if changed {
                            emit(&root_undo_change, state);
                            retain_selected_focus(state, focus_gen, focus_mounts, scope_id);
                        }
                    }
                    Some(GraphShortcut::Redo) => {
                        evt.prevent_default();
                        let changed = state.write().redo();
                        if changed {
                            emit(&root_redo_change, state);
                            retain_selected_focus(state, focus_gen, focus_mounts, scope_id);
                        }
                    }
                    Some(GraphShortcut::Delete) => {
                        evt.prevent_default();
                        let target_node = state
                            .read()
                            .selected_node()
                            .map(|id| id.to_owned());
                        let target_edge = state
                            .read()
                            .selected_edge()
                            .map(|id| id.to_owned());
                        let forget_id = target_node
                            .as_ref()
                            .map(|id| format!("graph-node-{id}"))
                            .or_else(|| target_edge.as_ref().map(|id| format!("graph-edge-{id}")));
                        let changed = if let Some(node_id) = target_node {
                            let mut editor = state.write();
                            matches!(editor.remove_node(&node_id), Ok(true))
                        } else if let Some(edge_id) = target_edge {
                            let mut editor = state.write();
                            matches!(editor.remove_edge(&edge_id), Ok(true))
                        } else {
                            false
                        };
                        if changed {
                            emit(&root_delete_change, state);
                            if let Some(forget_id) = forget_id.as_deref() {
                                forget_mount(focus_mounts, forget_id);
                            }
                            retain_selected_focus(state, focus_gen, focus_mounts, scope_id);
                        }
                    }
                    None => {
                        if evt.key() == Key::Named(NamedKey::Escape) {
                            state.write().cancel_link();
                            xy_drag.set(None);
                        }
                    }
                }
            },
            div { class: "graph-editor-bar",
                if editable {
                    button {
                        r#type: "button",
                        class: "fx-btn fx-btn-ghost",
                        aria_expanded: if simulation.is_some() { "true" } else { "false" },
                        onclick: move |_| simulating.toggle(),
                        if simulation.is_some() { "Close simulation" } else { "Simulate graph" }
                    }
                }
                span { class: "fx-muted", "Preview" }
                for breakpoint_item in [
                    GraphBreakpoint::Compact,
                    GraphBreakpoint::Medium,
                    GraphBreakpoint::Wide,
                ] {
                    {
                        let pressed = if breakpoint_item == breakpoint {
                            "true"
                        } else {
                            "false"
                        };
                        let breakpoint_label = breakpoint_item.label();
                        let breakpoint_note = format!("{breakpoint_label} preview");
                        rsx! {
                            button {
                                key: "{breakpoint_label}",
                                class: "fx-btn fx-btn-ghost",
                                r#type: "button",
                                aria_label: "{breakpoint_note}",
                                aria_pressed: "{pressed}",
                                onclick: move |_| {
                                    state.write().set_breakpoint(breakpoint_item);
                                },
                                "{breakpoint_label}"
                            }
                        }
                    }
                }
                span { class: "fx-muted", "{width}px" }
                if !editable {
                    span { class: "fx-muted", "Read-only" }
                }
                if editable {
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        disabled: !can_undo,
                        onclick: move |_| {
                            let changed = state.write().undo();
                            if changed {
                                emit(&undo_change, state);
                            }
                        },
                        "Undo"
                    }
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        disabled: !can_redo,
                        onclick: move |_| {
                            let changed = state.write().redo();
                            if changed {
                                emit(&redo_change, state);
                            }
                        },
                        "Redo"
                    }
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        disabled: pending,
                        onclick: move |_| {
                            let new_id = state.read().next_node_id();
                            let added = state.write().add_node(&new_id, GraphNodeKind::Task);
                            if let Ok(created_id) = added {
                                emit(&add_change, state);
                                focus_now(focus_gen, focus_mounts, scope_id, &format!("graph-node-{created_id}"));
                            }
                        },
                        "Add task"
                    }
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        disabled: pending,
                        onclick: move |_| {
                            let new_id = state.read().next_node_id();
                            let added = state.write().add_node(&new_id, GraphNodeKind::Approval);
                            if let Ok(created_id) = added {
                                emit(&add_approval_change, state);
                                focus_now(focus_gen, focus_mounts, scope_id, &format!("graph-node-{created_id}"));
                            }
                        },
                        "Add approval"
                    }
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        disabled: pending || !pair_ready,
                        onclick: move |_| {
                            let added = state.write().insert_split_join_on_selected_edge();
                            if let Ok(created_id) = added {
                                emit(&add_pair_change, state);
                                focus_now(focus_gen, focus_mounts, scope_id, &format!("graph-node-{created_id}"));
                            }
                        },
                        "Add parallel branches"
                    }
                    if pending {
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                let changed = state.write().accept();
                                if changed {
                                    emit(&accept_change, state);
                                }
                            },
                            "Accept"
                        }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                let changed = state.write().rollback();
                                if changed {
                                    emit(&discard_change, state);
                                }
                            },
                            "Discard"
                        }
                    }
                }
            }
            if let Some(message) = shown_error.as_ref() {
                p { class: "fx-error", role: "alert", "{message}" }
            }
            if let Some(source) = link_source.as_ref() {
                p {
                    class: "fx-muted",
                    role: "status",
                    "Linking from {source}. Choose a target node or press Escape to cancel."
                }
            }
            if editable {
                p {
                    class: "fx-muted",
                    "Drag a node on the canvas to move it. Press Enter on a node to start or finish a link. Arrow keys reorder the focused node. Ctrl+Z undoes, Ctrl+Shift+Z redoes, Delete removes the selected node or connection. Escape cancels linking."
                }
            }
            if editable {
                if let Some(selected_id) = selected_node_id.as_ref() {
                    div { class: "graph-editor-rename",
                        label { class: "fx-muted", "Label for {selected_id}" }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            aria_label: "Node label for {selected_id}",
                            value: "{inspector_text}",
                            oninput: move |evt| {
                                if let Some(input_id) = rename_input_id.as_ref() {
                                    let bound = rename_synced
                                        .peek()
                                        .as_ref()
                                        .is_some_and(|(synced_id, _)| synced_id == input_id);
                                    if !bound {
                                        rename_synced.set(Some((
                                            input_id.clone(),
                                            rename_input_label.clone().unwrap_or_default(),
                                        )));
                                    }
                                }
                                rename_text.set(evt.value());
                            },
                            onkeydown: move |evt| {
                                evt.stop_propagation();
                                if evt.key() == Key::Named(NamedKey::Enter) {
                                    evt.prevent_default();
                                    if let Some(commit_id) = rename_enter_id.as_ref() {
                                        let label = if rename_synced
                                            .peek()
                                            .as_ref()
                                            .is_some_and(|(synced_id, _)| synced_id == commit_id)
                                        {
                                            rename_text.read().clone()
                                        } else {
                                            rename_enter_text.clone()
                                        };
                                        let current = state.read().selected_node()
                                            == Some(commit_id.as_str());
                                        let changed = current && {
                                            let mut editor = state.write();
                                            matches!(editor.rename_node(commit_id, Some(&label)), Ok(true))
                                        };
                                        if changed {
                                            emit(&rename_change, state);
                                            focus_now(focus_gen, focus_mounts, scope_id, &format!("graph-node-{commit_id}"));
                                        }
                                    }
                                }
                            },
                        }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            disabled: pending,
                            onclick: move |_| {
                                if let Some(commit_id) = rename_commit_id.as_ref() {
                                    let label = if rename_synced
                                        .peek()
                                        .as_ref()
                                        .is_some_and(|(synced_id, _)| synced_id == commit_id)
                                    {
                                        rename_text.read().clone()
                                    } else {
                                        rename_bound_text.clone()
                                    };
                                    let current = state.read().selected_node()
                                        == Some(commit_id.as_str());
                                    let changed = current && {
                                        let mut editor = state.write();
                                        matches!(editor.rename_node(commit_id, Some(&label)), Ok(true))
                                    };
                                    if changed {
                                        emit(&rename_change, state);
                                        focus_now(focus_gen, focus_mounts, scope_id, &format!("graph-node-{commit_id}"));
                                    }
                                }
                            },
                            "Rename"
                        }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            disabled: pending,
                            onclick: move |_| {
                                if let Some(clear_id) = rename_clear_id.as_ref() {
                                    let current = state.read().selected_node()
                                        == Some(clear_id.as_str());
                                    let changed = current && {
                                        let mut editor = state.write();
                                        matches!(editor.rename_node(clear_id, None), Ok(true))
                                    };
                                    if changed {
                                        emit(&rename_clear_change, state);
                                        focus_now(focus_gen, focus_mounts, scope_id, &format!("graph-node-{clear_id}"));
                                    }
                                }
                            },
                            "Clear label"
                        }
                    }
                }
            }
            if nodes.is_empty() {
                p { class: "fx-muted", "No nodes to show" }
            }
            if breakpoint == GraphBreakpoint::Compact {
                div {
                    class: "graph-editor-nodes",
                    style: "display:flex;flex-direction:column;gap:0.5rem;",
                    for node in &nodes {
                        {
                            node_tile(node.clone(), "", state, xy_drag, focus_gen, focus_mounts, measured_canvas, scope_id, on_change.clone())
                        }
                    }
                }
            } else {
                div {
                    id: "graph-editor-canvas",
                    class: "graph-editor-canvas-wrap",
                    style: "position:relative;",
                    onmounted: move |evt| measure_canvas(evt, measured_canvas, focus_mounts),
                    onpointermove: move |evt| {
                        let client = evt.client_coordinates();
                        let mut session = { xy_drag.read().clone() };
                        if move_drag_for_pointer(&mut session, evt.pointer_id(), client.x, client.y) {
                            xy_drag.set(session);
                        }
                    },
                    onpointerup: move |evt| {
                        let mut session = { xy_drag.read().clone() };
                        if let Some(finished) = take_drag_for_pointer(&mut session, evt.pointer_id()) {
                            xy_drag.set(None);
                            let (target_x, target_y) = finished.point();
                            let changed = {
                                let mut editor = state.write();
                                matches!(editor.move_node_xy(&finished.id, target_x, target_y), Ok(true))
                            };
                            if changed {
                                emit(&canvas_change, state);
                            }
                            focus_now(focus_gen, focus_mounts, scope_id, &format!("graph-node-{}", finished.id));
                        }
                    },
                    onpointercancel: move |evt| {
                        let mut session = { xy_drag.read().clone() };
                        if take_drag_for_pointer(&mut session, evt.pointer_id()).is_some() {
                            xy_drag.set(None);
                        }
                    },
                    onlostpointercapture: move |evt| {
                        let mut session = { xy_drag.read().clone() };
                        if take_drag_for_pointer(&mut session, evt.pointer_id()).is_some() {
                            xy_drag.set(None);
                        }
                    },
                    div {
                        aria_hidden: "true",
                    svg {
                        class: "graph-editor-edges",
                        view_box: "0 0 1000 1000",
                        preserve_aspect_ratio: "none",
                        style: "display:block;width:100%;height:auto;",
                        onmounted: move |evt| register_svg_mount(focus_mounts, evt),
                        for edge in &edges {
                            {
                                let from_pos = positions.get(&edge.from).copied().unwrap_or((500, 500));
                                let to_pos = positions.get(&edge.to).copied().unwrap_or((500, 500));
                                let edge_key = edge.id.clone();
                                let edge_class = if edge.kind == GraphEdgeKind::Back {
                                    "graph-editor-edge graph-editor-edge-back"
                                } else {
                                    "graph-editor-edge graph-editor-edge-next"
                                };
                                rsx! {
                                    line {
                                        key: "line-{edge_key}",
                                        x1: "{from_pos.0}",
                                        y1: "{from_pos.1}",
                                        x2: "{to_pos.0}",
                                        y2: "{to_pos.1}",
                                        class: "{edge_class}",
                                        stroke: "currentColor",
                                        stroke_width: "2",
                                    }
                                }
                            }
                        }
                    }
                    }
                    for node in &nodes {
                        {
                            let (display_x, display_y) = positions
                                .get(&node.id)
                                .copied()
                                .unwrap_or((node.x, node.y));
                            let node_style = format!(
                                "position:absolute;left:{}%;top:{}%;transform:translate(-50%,-50%);",
                                display_x / 10,
                                display_y / 10
                            );
                            node_tile(node.clone(), &node_style, state, xy_drag, focus_gen, focus_mounts, measured_canvas, scope_id, on_change.clone())
                        }
                    }
                }
            }
            div { class: "graph-editor-order", role: "region", aria_label: "Node order",
                p { class: "fx-muted", "Node order" }
                for (position, node) in nodes.iter().enumerate() {
                    {
                        order_row(node.clone(), position, last, state, reorder_drag, focus_gen, focus_mounts, scope_id, on_change.clone())
                    }
                }
            }
            div { class: "graph-editor-edges-panel", role: "region", aria_label: "Connections",
                p { class: "fx-muted", "Connections" }
                if edges.is_empty() {
                    p { class: "fx-muted", "No connections" }
                }
                for edge in &edges {
                    {
                        let is_selected = selected_edge.as_deref() == Some(edge.id.as_str());
                        edge_row(edge.clone(), is_selected, editable, pending, state, focus_gen, focus_mounts, scope_id, on_change.clone())
                    }
                }
            }
        }
        if let Some(projected) = simulation {
            crate::graph_debugger::GraphDebugger {
                document: projected,
                input: crate::graph_debugger::DebugInput::default(),
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod render_harness {
    use dioxus::prelude::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct El {
        tag: String,
        text: String,
        attrs: Vec<(String, String)>,
        kids: Vec<usize>,
        parent: Option<usize>,
    }

    impl El {
        fn blank(tag: &str) -> Self {
            Self {
                tag: tag.to_owned(),
                text: String::new(),
                attrs: Vec::new(),
                kids: Vec::new(),
                parent: None,
            }
        }
    }

    struct Tree {
        els: Vec<El>,
        by_id: std::collections::HashMap<usize, usize>,
        stack: Vec<usize>,
    }

    impl Tree {
        fn new() -> Self {
            Self {
                els: vec![El::blank("#root")],
                by_id: std::collections::HashMap::from([(0, 0)]),
                stack: Vec::new(),
            }
        }

        fn top(&self) -> usize {
            *self.stack.last().expect("mutation stack")
        }

        fn detach(&mut self, idx: usize) {
            if let Some(parent) = self.els[idx].parent.take() {
                let par = &mut self.els[parent];
                par.kids.retain(|kid| *kid != idx);
            }
        }

        fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
            for (offset, item) in items.iter().enumerate() {
                self.detach(*item);
                self.els[*item].parent = Some(parent);
                self.els[parent].kids.insert(at + offset, *item);
            }
        }

        fn clone_sub(&mut self, idx: usize) -> usize {
            let src = &self.els[idx];
            let copy = El {
                tag: src.tag.clone(),
                text: src.text.clone(),
                attrs: src.attrs.clone(),
                kids: Vec::new(),
                parent: None,
            };
            let at = self.els.len();
            self.els.push(copy);
            let kids = self.els[idx].kids.clone();
            for kid in kids {
                let copy_at = self.clone_sub(kid);
                self.els[copy_at].parent = Some(at);
                self.els[at].kids.push(copy_at);
            }
            at
        }

        fn apply(&mut self, mutations: dioxus::dioxus_vdom::Mutations) {
            use dioxus::dioxus_vdom::{AttributeValue, Mutation};
            for edit in mutations.edits {
                match edit {
                    Mutation::PushId { id } => {
                        let node = self.by_id[&id.raw()];
                        self.stack.push(node);
                    }
                    Mutation::SetId { id } => {
                        let node = self.top();
                        self.by_id.insert(id.raw(), node);
                    }
                    Mutation::Child { index } => {
                        let parent = self.top();
                        let kid = self.els[parent].kids[index];
                        *self.stack.last_mut().expect("mutation stack") = kid;
                    }
                    Mutation::Pop => {
                        self.stack.pop();
                    }
                    Mutation::CreateElement { tag, .. } => {
                        let at = self.els.len();
                        self.els.push(El::blank(&tag));
                        self.stack.push(at);
                    }
                    Mutation::CreateText { value } => {
                        let at = self.els.len();
                        let mut el = El::blank("");
                        el.text = value;
                        self.els.push(el);
                        self.stack.push(at);
                    }
                    Mutation::Clone => {
                        let node = self.top();
                        let copy = self.clone_sub(node);
                        *self.stack.last_mut().expect("mutation stack") = copy;
                    }
                    Mutation::AppendChildren { m } => {
                        let parent_at = self.stack.len() - m - 1;
                        let parent = self.stack[parent_at];
                        let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                        let at = self.els[parent].kids.len();
                        self.insert(parent, at, &items);
                    }
                    Mutation::ReplaceWith { m } => {
                        let target_at = self.stack.len() - m - 1;
                        let target = self.stack[target_at];
                        let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                        self.stack.pop();
                        if let Some(parent) = self.els[target].parent {
                            let at = self.els[parent]
                                .kids
                                .iter()
                                .position(|kid| *kid == target)
                                .expect("replace target");
                            self.detach(target);
                            self.insert(parent, at, &items);
                        }
                    }
                    Mutation::InsertAfter { m } => {
                        let anchor_at = self.stack.len() - m - 1;
                        let anchor = self.stack[anchor_at];
                        let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                        if let Some(parent) = self.els[anchor].parent {
                            let at = self.els[parent]
                                .kids
                                .iter()
                                .position(|kid| *kid == anchor)
                                .expect("insert anchor")
                                + 1;
                            self.insert(parent, at, &items);
                        }
                    }
                    Mutation::InsertBefore { m } => {
                        let anchor_at = self.stack.len() - m - 1;
                        let anchor = self.stack[anchor_at];
                        let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                        if let Some(parent) = self.els[anchor].parent {
                            let at = self.els[parent]
                                .kids
                                .iter()
                                .position(|kid| *kid == anchor)
                                .expect("insert anchor");
                            self.insert(parent, at, &items);
                        }
                    }
                    Mutation::SetAttribute { name, value, .. } => {
                        let node = self.top();
                        let text = match value {
                            AttributeValue::Text(found) => Some(found),
                            AttributeValue::Int(found) => Some(found.to_string()),
                            AttributeValue::Float(found) => Some(found.to_string()),
                            AttributeValue::Bool(found) => Some(found.to_string()),
                            AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
                        };
                        let el = &mut self.els[node];
                        el.attrs.retain(|(key, _)| *key != name);
                        if let Some(text) = text {
                            el.attrs.push((name, text));
                        }
                    }
                    Mutation::SetText { value } => {
                        let node = self.top();
                        self.els[node].text = value;
                        let kids = std::mem::take(&mut self.els[node].kids);
                        for kid in kids {
                            self.els[kid].parent = None;
                        }
                    }
                    Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                    Mutation::Remove => {
                        if let Some(node) = self.stack.pop() {
                            self.detach(node);
                        }
                    }
                }
            }
        }

        fn text_of(&self, idx: usize) -> String {
            let mut out = self.els[idx].text.clone();
            for kid in self.els[idx].kids.clone() {
                out.push_str(&self.text_of(kid));
            }
            out
        }

        fn attr(&self, idx: usize, name: &str) -> Option<&str> {
            self.els[idx]
                .attrs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        }

        fn id_of(&self, idx: usize) -> Option<dioxus::dioxus_vdom::ElementId> {
            self.by_id
                .iter()
                .find(|(_, node)| **node == idx)
                .map(|(raw, _)| dioxus::dioxus_vdom::ElementId::from_raw(*raw))
        }

        fn all_text(&self) -> String {
            self.text_of(0)
        }

        fn idxs(&self) -> Vec<usize> {
            fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
                out.push(idx);
                for kid in tree.els[idx].kids.clone() {
                    walk(tree, kid, out);
                }
            }
            let mut idxs = Vec::new();
            walk(self, 0, &mut idxs);
            idxs
        }

        fn text_button(&self, label: &str) -> usize {
            self.idxs()
                .iter()
                .copied()
                .find(|idx| {
                    self.els[*idx].tag == "button" && self.text_of(*idx).trim() == label
                })
                .expect("button not found")
        }

        fn text_button_id(&self, label: &str) -> dioxus::dioxus_vdom::ElementId {
            let at = self.text_button(label);
            self.id_of(at).expect("button element id")
        }

        fn button_disabled(&self, label: &str) -> bool {
            let at = self.text_button(label);
            self.attr(at, "disabled") == Some("true")
        }

        fn attr_id(&self, name: &str, value: &str) -> dioxus::dioxus_vdom::ElementId {
            let at = self
                .idxs()
                .iter()
                .copied()
                .find(|idx| self.attr(*idx, name) == Some(value))
                .expect("element not found");
            self.id_of(at).expect("element id")
        }

        fn field_value(&self, aria: &str) -> String {
            let at = self
                .idxs()
                .iter()
                .copied()
                .find(|idx| {
                    self.els[*idx].tag == "input" && self.attr(*idx, "aria-label") == Some(aria)
                })
                .expect("input not found");
            self.attr(at, "value").unwrap_or_default().to_owned()
        }

        fn class_by_id(&self, dom_id: &str) -> String {
            let at = self
                .idxs()
                .iter()
                .copied()
                .find(|idx| self.attr(*idx, "id") == Some(dom_id))
                .expect("element not found");
            self.attr(at, "class").unwrap_or_default().to_owned()
        }
    }

    pub(crate) struct ClickData;

    impl dioxus::html::InteractionLocation for ClickData {
        fn client_coordinates(&self) -> dioxus::html::geometry::ClientPoint {
            dioxus::html::geometry::ClientPoint::new(0.0, 0.0)
        }

        fn screen_coordinates(&self) -> dioxus::html::geometry::ScreenPoint {
            dioxus::html::geometry::ScreenPoint::new(0.0, 0.0)
        }

        fn page_coordinates(&self) -> dioxus::html::geometry::PagePoint {
            dioxus::html::geometry::PagePoint::new(0.0, 0.0)
        }
    }

    impl dioxus::html::InteractionElementOffset for ClickData {
        fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
            dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
        }
    }

    impl dioxus::html::ModifiersInteraction for ClickData {
        fn modifiers(&self) -> dioxus::html::Modifiers {
            dioxus::html::Modifiers::empty()
        }
    }

    impl dioxus::html::PointerInteraction for ClickData {
        fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
            Some(dioxus::html::input_data::MouseButton::Primary)
        }

        fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
            dioxus::html::input_data::MouseButtonSet::new()
        }
    }

    impl dioxus::html::HasMouseData for ClickData {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    impl dioxus::html::HasPointerData for ClickData {
        fn pointer_id(&self) -> i32 {
            7
        }

        fn width(&self) -> f64 {
            0.0
        }

        fn height(&self) -> f64 {
            0.0
        }

        fn pressure(&self) -> f32 {
            0.0
        }

        fn tangential_pressure(&self) -> f32 {
            0.0
        }

        fn tilt_x(&self) -> i32 {
            0
        }

        fn tilt_y(&self) -> i32 {
            0
        }

        fn twist(&self) -> i32 {
            0
        }

        fn pointer_type(&self) -> String {
            "mouse".to_owned()
        }

        fn is_primary(&self) -> bool {
            true
        }

        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    pub(crate) struct FormText {
        pub(crate) value: String,
    }

    impl dioxus::html::HasFileData for FormText {
        fn files(&self) -> Vec<dioxus::html::FileData> {
            Vec::new()
        }
    }

    impl dioxus::html::HasFormData for FormText {
        fn value(&self) -> String {
            self.value.clone()
        }

        fn valid(&self) -> bool {
            true
        }

        fn values(&self) -> Vec<(String, dioxus::html::FormValue)> {
            vec![(
                "value".to_owned(),
                dioxus::html::FormValue::Text(self.value.clone()),
            )]
        }

        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    struct Conv;

    impl dioxus::html::HtmlEventConverter for Conv {
        fn convert_animation_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::AnimationData { panic!("unsupported") }
        fn convert_before_input_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::BeforeInputData { panic!("unsupported") }
        fn convert_cancel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CancelData { panic!("unsupported") }
        fn convert_clipboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ClipboardData { panic!("unsupported") }
        fn convert_composition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CompositionData { panic!("unsupported") }
        fn convert_drag_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::DragData { panic!("unsupported") }
        fn convert_focus_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FocusData { panic!("unsupported") }
        fn convert_form_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData {
            let data = e
                .downcast::<FormText>()
                .expect("form text events carry text");
            dioxus::html::FormData::new(FormText {
                value: data.value.clone(),
            })
        }
        fn convert_image_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ImageData { panic!("unsupported") }
        fn convert_keyboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData { panic!("unsupported") }
        fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
        fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
        fn convert_mouse_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
            let _ = e.downcast::<dioxus::html::MouseData>().expect("mouse data");
            dioxus::html::MouseData::new(ClickData)
        }
        fn convert_pointer_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::PointerData {
            let _ = e.downcast::<dioxus::html::PointerData>().expect("pointer data");
            dioxus::html::PointerData::new(ClickData)
        }
        fn convert_resize_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ResizeData { panic!("unsupported") }
        fn convert_scroll_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ScrollData { panic!("unsupported") }
        fn convert_selection_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::SelectionData { panic!("unsupported") }
        fn convert_toggle_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ToggleData { panic!("unsupported") }
        fn convert_touch_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TouchData { panic!("unsupported") }
        fn convert_transition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TransitionData { panic!("unsupported") }
        fn convert_visible_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::VisibleData { panic!("unsupported") }
        fn convert_wheel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::WheelData { panic!("unsupported") }
    }

    pub(crate) fn install() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(Conv)));
    }

    pub(crate) fn held<T: Clone + PartialEq + 'static>() -> Rc<RefCell<Option<Signal<T>>>> {
        Rc::new(RefCell::new(None))
    }

    pub(crate) struct Live<T> {
        dom: dioxus::dioxus_vdom::VirtualDom,
        tree: Tree,
        held: Rc<RefCell<Option<Signal<T>>>>,
    }

    impl<T: Clone + PartialEq + 'static> Live<T> {
        pub(crate) fn start<P: Clone + PartialEq + 'static>(
            root: fn(P) -> Element,
            props: P,
            held: Rc<RefCell<Option<Signal<T>>>>,
        ) -> Self {
            install();
            let mut live = Self {
                dom: dioxus::dioxus_vdom::VirtualDom::new_with_props(root, props),
                tree: Tree::new(),
                held,
            };
            let mutations = live.dom.rebuild_to_vec();
            live.tree.apply(mutations);
            live.settle();
            live
        }

        fn settle(&mut self) {
            for _ in 0..64 {
                self.dom.process_events();
                let mutations = self.dom.render_immediate_to_vec();
                let done = mutations.edits.is_empty();
                self.tree.apply(mutations);
                if done {
                    break;
                }
            }
        }

        pub(crate) fn set(&mut self, value: T) {
            let mut held = *self
                .held
                .borrow()
                .as_ref()
                .expect("root held signal");
            held.set(value);
            self.settle();
        }

        pub(crate) fn click(&mut self, label: &str) {
            let id = self.tree.text_button_id(label);
            let event = dioxus::dioxus_vdom::Event::new(
                Rc::new(dioxus::html::PlatformEventData::new(Box::new(
                    dioxus::html::MouseData::new(ClickData),
                ))) as Rc<dyn std::any::Any>,
                true,
            );
            self.dom.runtime().handle_event_for_target(
                dioxus::dioxus_vdom::RenderTargetId::ROOT,
                "click",
                event,
                id,
            );
            self.settle();
        }

        pub(crate) fn text(&self) -> String {
            self.tree.all_text()
        }

        pub(crate) fn button_disabled(&self, label: &str) -> bool {
            self.tree.button_disabled(label)
        }

        pub(crate) fn input_value(&self, aria: &str) -> String {
            self.tree.field_value(aria)
        }

        pub(crate) fn class_of(&self, dom_id: &str) -> String {
            self.tree.class_by_id(dom_id)
        }

        pub(crate) fn type_input(&mut self, aria: &str, value: &str) {
            let id = self.tree.attr_id("aria-label", aria);
            let event = dioxus::dioxus_vdom::Event::new(
                Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
                    value: value.to_owned(),
                }))) as Rc<dyn std::any::Any>,
                true,
            );
            self.dom.runtime().handle_event_for_target(
                dioxus::dioxus_vdom::RenderTargetId::ROOT,
                "input",
                event,
                id,
            );
            self.settle();
        }

        pub(crate) fn pointer(&mut self, name: &str, dom_id: &str) {
            let id = self.tree.attr_id("id", dom_id);
            let data: Box<dyn std::any::Any> = match name {
                "click" | "contextmenu" | "dblclick" | "mousedown" | "mouseenter"
                | "mouseleave" | "mousemove" | "mouseout" | "mouseover" | "mouseup" => {
                    Box::new(dioxus::html::MouseData::new(ClickData))
                }
                "pointerdown" | "pointermove" | "pointerup" | "pointercancel"
                | "gotpointercapture" | "lostpointercapture" | "pointerenter" | "pointerleave"
                | "pointerover" | "pointerout" | "auxclick" => {
                    Box::new(dioxus::html::PointerData::new(ClickData))
                }
                _ => panic!("unsupported pointer event"),
            };
            let event = dioxus::dioxus_vdom::Event::new(
                Rc::new(dioxus::html::PlatformEventData::new(data)) as Rc<dyn std::any::Any>,
                true,
            );
            self.dom.runtime().handle_event_for_target(
                dioxus::dioxus_vdom::RenderTargetId::ROOT,
                name,
                event,
                id,
            );
            self.settle();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_editor::render_harness::{Live, held};

    fn n(id: &str, kind: GraphNodeKind, order: u32) -> GraphNodeView {
        GraphNodeView::new(id, kind, order, 100 + order * 100, 500)
    }

    fn e(id: &str, from: &str, to: &str) -> GraphEdgeView {
        GraphEdgeView::new(id, from, to, GraphEdgeKind::Next)
    }

    fn cfg(text: &str) -> Option<String> {
        Some(text.to_owned())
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

    fn branch() -> GraphDocumentView {
        let mut gate = n("c", GraphNodeKind::Condition, 1);
        gate.config = cfg("{\"conditionId\":\"route-1\"}");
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

    fn looped() -> GraphDocumentView {
        let mut gate = n("c", GraphNodeKind::Condition, 1);
        gate.config = cfg("{\"conditionId\":\"route-1\"}");
        let mut iteration = n("l", GraphNodeKind::Loop, 3);
        iteration.config = cfg("{\"maxIterations\":3}");
        GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                gate,
                n("t", GraphNodeKind::Task, 2),
                iteration,
                n("e", GraphNodeKind::End, 4),
            ],
            vec![
                e("e1", "s", "c"),
                e("e2", "c", "t"),
                GraphEdgeView::new("e3", "t", "l", GraphEdgeKind::Back),
                e("e4", "c", "l"),
                e("e5", "l", "e"),
            ],
        )
    }

    fn split_joined() -> GraphDocumentView {
        let mut fork = n("sp", GraphNodeKind::Split, 1);
        fork.config = cfg("{\"join\":\"j\"}");
        GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                fork,
                n("a", GraphNodeKind::Task, 2),
                n("b", GraphNodeKind::Task, 3),
                n("j", GraphNodeKind::Join, 4),
                n("e", GraphNodeKind::End, 5),
            ],
            vec![
                e("e1", "s", "sp"),
                e("e2", "sp", "a"),
                e("e3", "sp", "b"),
                e("e4", "a", "j"),
                e("e5", "b", "j"),
                e("e6", "j", "e"),
            ],
        )
    }

    fn state(document: GraphDocumentView) -> GraphEditorState {
        GraphEditorState::new(document, true, 1600)
    }

    #[derive(Clone, PartialEq)]
    struct EditorPayload {
        document: GraphDocumentView,
        can_edit: bool,
        preview_width: u32,
    }

    type Held = std::rc::Rc<std::cell::RefCell<Option<Signal<EditorPayload>>>>;

    #[derive(Clone, PartialEq, Props)]
    struct EditorRootProps {
        held: Held,
        initial: EditorPayload,
    }

    fn editor_root(props: EditorRootProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held.borrow_mut() = Some(current);
        let payload = current.read().clone();
        rsx! {
            GraphEditor {
                document: payload.document,
                can_edit: payload.can_edit,
                preview_width: payload.preview_width,
                on_change: None,
            }
        }
    }

    fn labelled(document: &mut GraphDocumentView, id: &str, label: &str) {
        for node in &mut document.nodes {
            if node.id == id {
                node.label = cfg(label);
            }
        }
    }

    fn first() -> GraphDocumentView {
        let mut document = chain();
        labelled(&mut document, "a", "Alpha stage");
        labelled(&mut document, "b", "Beta stage");
        document
    }

    fn second() -> GraphDocumentView {
        let mut document = branch();
        labelled(&mut document, "a", "Charlie stage");
        labelled(&mut document, "b", "Delta stage");
        document
    }

    #[test]
    fn valid_documents_pass_and_wire_kinds_match_the_contract() {
        assert_eq!(chain().validate(), Ok(()));
        assert_eq!(branch().validate(), Ok(()));
        assert_eq!(looped().validate(), Ok(()));
        assert_eq!(GraphNodeKind::Condition.wire(), "condition");
        assert_eq!(GraphNodeKind::from_wire("loop"), Some(GraphNodeKind::Loop));
        assert_eq!(GraphNodeKind::from_wire("bogus"), None);
        assert_eq!(GraphEdgeKind::Back.wire(), "back");
        assert_eq!(GraphEdgeKind::from_wire("next"), Some(GraphEdgeKind::Next));
        let wire = looped().wire();
        assert_eq!(wire.schema_version, GRAPH_SCHEMA_VERSION);
        assert_eq!(wire.nodes[3].kind, GraphNodeKind::Loop);
        assert_eq!(wire.edges[2].kind, GraphEdgeKind::Back);
    }

    #[test]
    fn split_join_kinds_round_trip_through_wire() {
        assert_eq!(GraphNodeKind::Split.label(), "Split");
        assert_eq!(GraphNodeKind::Join.label(), "Join");
        assert_eq!(GraphNodeKind::Split.wire(), "split");
        assert_eq!(GraphNodeKind::Join.wire(), "join");
        assert_eq!(GraphNodeKind::from_wire("split"), Some(GraphNodeKind::Split));
        assert_eq!(GraphNodeKind::from_wire("join"), Some(GraphNodeKind::Join));
        let document = split_joined();
        assert_eq!(document.validate(), Ok(()));
        let wire = document.wire();
        assert_eq!(wire.nodes[1].kind, GraphNodeKind::Split);
        assert_eq!(
            wire.nodes[1].config.as_deref(),
            Some("{\"join\":\"j\"}")
        );
        assert_eq!(wire.nodes[4].kind, GraphNodeKind::Join);
        assert_eq!(wire.nodes[4].config, None);
        let restored = GraphDocumentView::from_wire(wire.clone()).expect("valid wire");
        assert_eq!(restored.validate(), Ok(()));
        assert_eq!(restored.wire(), wire);
        assert_eq!(restored.node("sp").unwrap().kind, GraphNodeKind::Split);
        assert_eq!(restored.node("j").unwrap().kind, GraphNodeKind::Join);
        let mut fork = n("sp", GraphNodeKind::Split, 1);
        fork.config = cfg("{ \"join\" : \"j\" }");
        let empty_branch = GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                fork,
                n("a", GraphNodeKind::Task, 2),
                n("j", GraphNodeKind::Join, 4),
                n("e", GraphNodeKind::End, 5),
            ],
            vec![
                e("e1", "s", "sp"),
                e("e2", "sp", "a"),
                e("e3", "sp", "j"),
                e("e4", "a", "j"),
                e("e6", "j", "e"),
            ],
        );
        assert_eq!(empty_branch.validate(), Ok(()));
    }

    #[test]
    fn split_join_malformed_shapes_are_rejected() {
        let mut missing = split_joined();
        missing.nodes[1].config = None;
        assert_eq!(
            missing.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut empty = split_joined();
        empty.nodes[1].config = cfg("{}");
        assert_eq!(
            empty.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut extra = split_joined();
        extra.nodes[1].config = cfg("{\"join\":\"j\",\"mode\":\"all\"}");
        assert_eq!(
            extra.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut trailing_member = split_joined();
        trailing_member.nodes[1].config = cfg("{\"join\":\"j\"},\"mode\":\"all\"");
        assert_eq!(
            trailing_member.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut shadowed_data = split_joined();
        shadowed_data.nodes[1].config = cfg("\"x\",\"data\":{\"join\":\"j\"}");
        assert_eq!(
            shadowed_data.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut trailing_data = split_joined();
        trailing_data.nodes[1].config = cfg("{\"join\":\"j\"},\"data\":{\"join\":\"ghost\"}");
        assert_eq!(
            trailing_data.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut duplicate_data = split_joined();
        duplicate_data.nodes[1].config = cfg("{\"join\":\"ghost\"},\"data\":{\"join\":\"j\"}");
        assert_eq!(
            duplicate_data.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut escaped_data = split_joined();
        escaped_data.nodes[1].config = cfg("{\"join\":\"j\"},\"\\u0064ata\":{\"join\":\"ghost\"}");
        assert_eq!(
            escaped_data.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut trailing_value = split_joined();
        trailing_value.nodes[1].config = cfg("{\"join\":\"j\"} {\"join\":\"ghost\"}");
        assert_eq!(
            trailing_value.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut envelope_shape = split_joined();
        envelope_shape.nodes[1].config = cfg("{\"data\":{\"join\":\"j\"}}");
        assert_eq!(
            envelope_shape.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut numeric = split_joined();
        numeric.nodes[1].config = cfg("{\"join\":7}");
        assert_eq!(
            numeric.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut ghost = split_joined();
        ghost.nodes[1].config = cfg("{\"join\":\"ghost\"}");
        assert_eq!(
            ghost.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut wrong_target = split_joined();
        wrong_target.nodes[1].config = cfg("{\"join\":\"a\"}");
        assert_eq!(
            wrong_target.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut self_target = split_joined();
        self_target.nodes[1].config = cfg("{\"join\":\"sp\"}");
        assert_eq!(
            self_target.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut join_config = split_joined();
        join_config.nodes[4].config = cfg("{}");
        assert_eq!(
            join_config.validate(),
            Err(GraphValidationError::InvalidConfig("j".to_owned()))
        );
        let mut gate = n("c", GraphNodeKind::Condition, 1);
        gate.config = cfg("{\"conditionId\":\"route-1\"}");
        let orphan = GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                gate,
                n("a", GraphNodeKind::Task, 2),
                n("b", GraphNodeKind::Task, 3),
                n("j", GraphNodeKind::Join, 4),
                n("e", GraphNodeKind::End, 5),
            ],
            vec![
                e("e1", "s", "c"),
                e("e2", "c", "a"),
                e("e3", "c", "b"),
                e("e4", "a", "j"),
                e("e5", "b", "j"),
                e("e6", "j", "e"),
            ],
        );
        assert_eq!(
            orphan.validate(),
            Err(GraphValidationError::InvalidConfig("j".to_owned()))
        );
        let mut second_fork = n("sp2", GraphNodeKind::Split, 9);
        second_fork.config = cfg("{\"join\":\"j\"}");
        let mut duplicate_claim = split_joined();
        duplicate_claim.nodes.push(second_fork);
        assert_eq!(
            duplicate_claim.validate(),
            Err(GraphValidationError::InvalidConfig("sp2".to_owned()))
        );
        let mut fork = n("sp", GraphNodeKind::Split, 1);
        fork.config = cfg("{\"join\":\"j\"}");
        let single_out = GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                fork,
                n("a", GraphNodeKind::Task, 2),
                n("j", GraphNodeKind::Join, 4),
                n("e", GraphNodeKind::End, 5),
            ],
            vec![
                e("e1", "s", "sp"),
                e("e2", "sp", "a"),
                e("e4", "a", "j"),
                e("e6", "j", "e"),
            ],
        );
        assert_eq!(
            single_out.validate(),
            Err(GraphValidationError::PortMismatch("sp".to_owned()))
        );
        let mut duplicate_head = split_joined();
        duplicate_head.edges.push(e("e9", "sp", "a"));
        assert_eq!(
            duplicate_head.validate(),
            Err(GraphValidationError::DuplicateLink(
                "sp".to_owned(),
                "a".to_owned(),
                GraphEdgeKind::Next,
            ))
        );
        let mut wide_join = split_joined();
        wide_join.nodes.push(n("z", GraphNodeKind::Task, 9));
        wide_join.edges.push(e("e9", "j", "z"));
        wide_join.edges.push(e("e10", "z", "e"));
        assert_eq!(
            wide_join.validate(),
            Err(GraphValidationError::PortMismatch("j".to_owned()))
        );
        let mut branch_gate = n("c", GraphNodeKind::Condition, 2);
        branch_gate.config = cfg("{\"conditionId\":\"route-1\"}");
        let mut fork = n("sp", GraphNodeKind::Split, 1);
        fork.config = cfg("{\"join\":\"j\"}");
        let escape = GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                fork,
                branch_gate,
                n("b", GraphNodeKind::Task, 3),
                n("j", GraphNodeKind::Join, 4),
                n("e", GraphNodeKind::End, 5),
            ],
            vec![
                e("e1", "s", "sp"),
                e("e2", "sp", "c"),
                e("e3", "sp", "b"),
                e("e4", "c", "j"),
                e("e5", "c", "e"),
                e("e6", "b", "j"),
                e("e7", "j", "e"),
            ],
        );
        assert_eq!(
            escape.validate(),
            Err(GraphValidationError::PortMismatch("sp".to_owned()))
        );
        let mut gate = n("c", GraphNodeKind::Condition, 1);
        gate.config = cfg("{\"conditionId\":\"route-1\"}");
        let mut fork = n("sp", GraphNodeKind::Split, 2);
        fork.config = cfg("{\"join\":\"j\"}");
        let external_feed = GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                gate,
                fork,
                n("x", GraphNodeKind::Task, 3),
                n("a", GraphNodeKind::Task, 4),
                n("b", GraphNodeKind::Task, 5),
                n("j", GraphNodeKind::Join, 6),
                n("e", GraphNodeKind::End, 7),
            ],
            vec![
                e("e1", "s", "c"),
                e("e2", "c", "sp"),
                e("e3", "c", "x"),
                e("e4", "x", "j"),
                e("e5", "sp", "a"),
                e("e6", "sp", "b"),
                e("e7", "a", "j"),
                e("e8", "b", "j"),
                e("e9", "j", "e"),
            ],
        );
        assert_eq!(
            external_feed.validate(),
            Err(GraphValidationError::PortMismatch("sp".to_owned()))
        );
        let mut bad_wire = split_joined().wire();
        bad_wire.nodes[1].config = cfg("{}");
        assert_eq!(
            GraphDocumentView::from_wire(bad_wire),
            Err(GraphEditError::Rejected(
                GraphValidationError::InvalidConfig("sp".to_owned())
            ))
        );
    }

    #[test]
    fn split_join_config_decodes_json_escapes() {
        let mut escaped_value = split_joined();
        escaped_value.nodes[1].config = cfg("{\"join\":\"\\u006a\"}");
        assert_eq!(escaped_value.validate(), Ok(()));
        let mut escaped_key = split_joined();
        escaped_key.nodes[1].config = cfg("{\"j\\u006fin\":\"j\"}");
        assert_eq!(escaped_key.validate(), Ok(()));
        let mut duplicate_key = split_joined();
        duplicate_key.nodes[1].config = cfg("{\"join\":\"ghost\",\"join\":\"j\"}");
        assert_eq!(
            duplicate_key.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut quoted_fork = n("sp", GraphNodeKind::Split, 1);
        quoted_fork.config = cfg("{\"join\":\"j\\\"1\"}");
        let quoted_join = GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                quoted_fork,
                n("a", GraphNodeKind::Task, 2),
                n("b", GraphNodeKind::Task, 3),
                n("j\"1", GraphNodeKind::Join, 4),
                n("e", GraphNodeKind::End, 5),
            ],
            vec![
                e("e1", "s", "sp"),
                e("e2", "sp", "a"),
                e("e3", "sp", "b"),
                e("e4", "a", "j\"1"),
                e("e5", "b", "j\"1"),
                e("e6", "j\"1", "e"),
            ],
        );
        assert_eq!(quoted_join.validate(), Ok(()));
        let mut bad_escape = split_joined();
        bad_escape.nodes[1].config = cfg("{\"join\":\"\\x\"}");
        assert_eq!(
            bad_escape.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut trailing = split_joined();
        trailing.nodes[1].config = cfg("{\"join\":\"j\"}tail");
        assert_eq!(
            trailing.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
        let mut decoded_space = split_joined();
        decoded_space.nodes[1].config = cfg("{\"join\":\"a\\u0020b\"}");
        assert_eq!(
            decoded_space.validate(),
            Err(GraphValidationError::InvalidConfig("sp".to_owned()))
        );
    }

    #[test]
    fn split_join_editor_edits_validate_atomically() {
        let mut editor = state(split_joined());
        assert_eq!(
            editor.connect("sp", "e", GraphEdgeKind::Next),
            Err(GraphEditError::Rejected(
                GraphValidationError::PortMismatch("sp".to_owned())
            ))
        );
        assert_eq!(editor.document().edges.len(), 6);
        assert!(!editor.has_pending());
        assert_eq!(
            editor.remove_node("j"),
            Err(GraphEditError::Rejected(
                GraphValidationError::InvalidConfig("sp".to_owned())
            ))
        );
        assert!(editor.document().node("j").is_some());
        assert!(!editor.has_pending());
        assert_eq!(editor.remove_node("a"), Ok(true));
        assert!(editor.has_pending());
        assert!(editor.accept());
        assert_eq!(editor.document().validate(), Ok(()));
        let mut chain_editor = state(chain());
        assert_eq!(
            chain_editor.add_node("node-1", GraphNodeKind::Split),
            Err(GraphEditError::Rejected(
                GraphValidationError::InvalidConfig("node-1".to_owned())
            ))
        );
        assert!(chain_editor.document().node("node-1").is_none());
        let mut join_editor = state(chain());
        assert_eq!(
            join_editor.add_node("node-1", GraphNodeKind::Join),
            Err(GraphEditError::Rejected(
                GraphValidationError::InvalidConfig("node-1".to_owned())
            ))
        );
        assert!(join_editor.document().node("node-1").is_none());
        assert!(!join_editor.has_pending());
    }

    #[test]
    fn split_join_pair_inserts_on_selected_next_edge() {
        let mut editor = state(chain());
        assert!(editor.select_edge("e2"));
        assert_eq!(
            editor.insert_split_join_on_selected_edge(),
            Ok("node-1".to_owned())
        );
        assert!(editor.has_pending());
        assert_eq!(editor.selected_node(), Some("node-1"));
        assert_eq!(editor.selected_edge(), None);
        let document = editor.document();
        assert_eq!(document.validate(), Ok(()));
        assert!(document.edge("e2").is_none());
        let split = document.node("node-1").unwrap();
        assert_eq!(split.kind, GraphNodeKind::Split);
        assert_eq!(split.config.as_deref(), Some("{\"join\":\"node-4\"}"));
        for branch_id in ["node-2", "node-3"] {
            let branch = document.node(branch_id).unwrap();
            assert_eq!(branch.kind, GraphNodeKind::Task);
            assert_eq!(branch.config, None);
            assert_eq!(branch.label, None);
        }
        let join = document.node("node-4").unwrap();
        assert_eq!(join.kind, GraphNodeKind::Join);
        assert_eq!(join.config, None);
        let mut links: Vec<(&str, &str)> = document
            .edges
            .iter()
            .map(|edge| (edge.from.as_str(), edge.to.as_str()))
            .collect();
        links.sort();
        assert_eq!(
            links,
            vec![
                ("a", "node-1"),
                ("b", "e"),
                ("node-1", "node-2"),
                ("node-1", "node-3"),
                ("node-2", "node-4"),
                ("node-3", "node-4"),
                ("node-4", "b"),
                ("s", "a"),
            ]
        );
        let wire = document.wire();
        let restored = GraphDocumentView::from_wire(wire.clone()).expect("valid wire");
        assert_eq!(restored.validate(), Ok(()));
        assert_eq!(restored.wire(), wire);
        assert!(editor.accept());
        assert!(editor.undo());
        assert_eq!(*editor.document(), chain());
        assert!(editor.redo());
        assert!(editor.document().node("node-4").is_some());
        assert_eq!(editor.document().validate(), Ok(()));
    }

    #[test]
    fn split_join_pair_rejects_invalid_locked_and_pending_edits_atomically() {
        let mut scoped = state(split_joined());
        let scoped_before = scoped.document().clone();
        assert!(matches!(
            scoped.insert_split_join_on_edge("e4", "sp2", "ta", "tb", "j2"),
            Err(GraphEditError::Rejected(_))
        ));
        assert_eq!(scoped.document(), &scoped_before);
        assert!(!scoped.has_pending());
        assert!(scoped.document().node("sp2").is_none());
        let mut duplicate = state(chain());
        let duplicate_before = duplicate.document().clone();
        assert_eq!(
            duplicate.insert_split_join_on_edge("e2", "sp", "a", "tb", "j"),
            Err(GraphEditError::Rejected(
                GraphValidationError::DuplicateNode("a".to_owned())
            ))
        );
        assert_eq!(duplicate.document(), &duplicate_before);
        assert!(!duplicate.has_pending());
        let mut looped_editor = state(looped());
        let looped_before = looped_editor.document().clone();
        assert_eq!(
            looped_editor.insert_split_join_on_edge("e3", "sp", "ta", "tb", "j"),
            Err(GraphEditError::NoAnchorEdge)
        );
        assert_eq!(looped_editor.document(), &looped_before);
        assert!(!looped_editor.has_pending());
        let mut unselected = state(chain());
        assert_eq!(
            unselected.insert_split_join_on_selected_edge(),
            Err(GraphEditError::NoAnchorEdge)
        );
        let mut locked = GraphEditorState::new(chain(), false, 1600);
        assert!(locked.select_edge("e2"));
        assert_eq!(
            locked.insert_split_join_on_edge("e2", "sp", "ta", "tb", "j"),
            Err(GraphEditError::Locked)
        );
        assert_eq!(
            locked.insert_split_join_on_selected_edge(),
            Err(GraphEditError::Locked)
        );
        assert_eq!(*locked.document(), chain());
        assert!(!locked.has_pending());
        let mut pending = state(chain());
        assert_eq!(
            pending.insert_split_join_on_edge("e1", "sp", "ta", "tb", "j"),
            Ok("sp".to_owned())
        );
        assert!(pending.has_pending());
        assert_eq!(pending.document().validate(), Ok(()));
        assert_eq!(
            pending.insert_split_join_on_edge("e3", "sp2", "ua", "ub", "j2"),
            Err(GraphEditError::Pending)
        );
        assert!(pending.rollback());
        assert_eq!(*pending.document(), chain());
        assert!(!pending.has_pending());
    }

    #[test]
    fn locked_editor_blocks_every_edit_and_clears_link_state() {
        let mut locked = GraphEditorState::new(chain(), false, 1600);
        assert_eq!(
            locked.connect("s", "b", GraphEdgeKind::Next),
            Err(GraphEditError::Locked)
        );
        assert_eq!(
            locked.move_node_by("a", MoveDir::Later),
            Err(GraphEditError::Locked)
        );
        assert_eq!(locked.remove_edge("e1"), Err(GraphEditError::Locked));
        assert_eq!(
            locked.retarget_edge("e1", "b", GraphEdgeKind::Next),
            Err(GraphEditError::Locked)
        );
        assert_eq!(locked.begin_link("a"), Err(GraphEditError::Locked));
        assert_eq!(
            locked.move_node_xy("a", 10, 10),
            Err(GraphEditError::Locked)
        );
        assert_eq!(locked.document().edges.len(), 3);
        assert!(!locked.has_pending());
        assert!(!locked.is_dirty());
        let mut editor = state(chain());
        assert!(editor.select_node("a"));
        assert_eq!(editor.begin_link("a"), Ok(true));
        editor.set_can_edit(false);
        assert_eq!(editor.selected_node(), None);
        assert_eq!(editor.link_source(), None);
        assert_eq!(
            editor.connect("a", "e", GraphEdgeKind::Next),
            Err(GraphEditError::Locked)
        );
        let mut history = state(chain());
        assert_eq!(history.move_node_by("b", MoveDir::Earlier), Ok(true));
        assert!(history.accept());
        assert_eq!(history.move_node_by("b", MoveDir::Later), Ok(true));
        assert!(history.has_pending());
        history.set_can_edit(false);
        assert!(!history.can_undo());
        assert!(!history.can_redo());
        assert!(!history.undo());
        assert!(!history.redo());
        assert!(history.has_pending());
        assert_eq!(history.order(), vec!["s", "a", "b", "e"]);
        history.set_can_edit(true);
        assert!(history.can_undo());
        assert!(history.undo());
        assert_eq!(history.order(), vec!["s", "b", "a", "e"]);
        assert!(!history.has_pending());
        let mut redoable = state(chain());
        assert_eq!(redoable.move_node_by("b", MoveDir::Earlier), Ok(true));
        assert!(redoable.accept());
        assert!(redoable.undo());
        assert!(redoable.can_redo());
        redoable.set_can_edit(false);
        assert!(!redoable.can_redo());
        assert!(!redoable.redo());
        assert_eq!(redoable.order(), vec!["s", "a", "b", "e"]);
        redoable.set_can_edit(true);
        assert!(redoable.redo());
        assert_eq!(redoable.order(), vec!["s", "b", "a", "e"]);
    }

    #[test]
    fn link_flow_completes_clears_and_keeps_source_on_rejection() {
        let mut editor = state(branch());
        assert_eq!(
            editor.complete_link("e", GraphEdgeKind::Next),
            Err(GraphEditError::NoLinkSource)
        );
        assert_eq!(editor.begin_link("c"), Ok(true));
        assert_eq!(editor.link_source(), Some("c"));
        assert_eq!(editor.begin_link("c"), Ok(true));
        assert_eq!(editor.link_source(), None);
        assert_eq!(editor.begin_link("c"), Ok(true));
        assert_eq!(
            editor.complete_link("e", GraphEdgeKind::Next),
            Ok("edge-1".to_owned())
        );
        assert_eq!(editor.link_source(), None);
        assert!(editor.has_pending());
        assert_eq!(editor.document().edges.len(), 6);
        assert!(editor.document().edge("edge-1").is_some());
        assert!(editor.accept());
        let mut rejected = state(chain());
        assert_eq!(rejected.begin_link("s"), Ok(true));
        assert_eq!(
            rejected.complete_link("b", GraphEdgeKind::Next),
            Err(GraphEditError::Rejected(
                GraphValidationError::PortMismatch("s".to_owned())
            ))
        );
        assert_eq!(rejected.link_source(), Some("s"));
        assert_eq!(rejected.document().edges.len(), 3);
        assert!(!rejected.has_pending());
        assert!(rejected.cancel_link());
        assert!(!rejected.cancel_link());
    }

    #[test]
    fn invalid_edges_are_rejected_without_touching_the_document() {
        let mut editor = state(branch());
        assert_eq!(
            editor.connect("c", "a", GraphEdgeKind::Next),
            Err(GraphEditError::Rejected(
                GraphValidationError::DuplicateLink(
                    "c".to_owned(),
                    "a".to_owned(),
                    GraphEdgeKind::Next,
                )
            ))
        );
        assert_eq!(
            editor.connect("a", "a", GraphEdgeKind::Next),
            Err(GraphEditError::Rejected(GraphValidationError::SelfEdge(
                "edge-1".to_owned()
            )))
        );
        assert_eq!(
            editor.connect("ghost", "a", GraphEdgeKind::Next),
            Err(GraphEditError::UnknownNode("ghost".to_owned()))
        );
        assert_eq!(
            editor.connect("a", "ghost", GraphEdgeKind::Next),
            Err(GraphEditError::UnknownNode("ghost".to_owned()))
        );
        assert_eq!(editor.document().edges.len(), 5);
        assert!(!editor.has_pending());
        assert!(!editor.can_undo());
        assert_eq!(
            editor.error(),
            Some(&GraphValidationError::SelfEdge("edge-1".to_owned()))
        );
    }

    #[test]
    fn remove_edge_rejects_breaking_moves_and_accepts_safe_ones() {
        let mut breaking = state(chain());
        assert_eq!(
            breaking.remove_edge("e2"),
            Err(GraphEditError::Rejected(GraphValidationError::Unreachable(
                "b".to_owned()
            )))
        );
        assert_eq!(breaking.document().edges.len(), 3);
        assert!(!breaking.has_pending());
        let mut editor = state(branch());
        assert_eq!(
            editor.connect("c", "e", GraphEdgeKind::Next),
            Ok("edge-1".to_owned())
        );
        assert!(editor.accept());
        assert_eq!(editor.document().edges.len(), 6);
        assert_eq!(editor.remove_edge("edge-1"), Ok(true));
        assert!(editor.has_pending());
        assert!(editor.accept());
        assert_eq!(editor.document().edges.len(), 5);
        assert_eq!(
            editor.remove_edge("ghost"),
            Err(GraphEditError::UnknownEdge("ghost".to_owned()))
        );
    }

    #[test]
    fn remove_selected_edge_moves_selection_to_its_source() {
        let mut editor = state(branch());
        assert_eq!(
            editor.connect("c", "e", GraphEdgeKind::Next),
            Ok("edge-1".to_owned())
        );
        assert!(editor.accept());
        assert!(editor.select_edge("edge-1"));
        assert_eq!(editor.remove_edge("edge-1"), Ok(true));
        assert_eq!(editor.selected_edge(), None);
        assert_eq!(editor.selected_node(), Some("c"));
        let mut other = state(branch());
        assert_eq!(
            other.connect("c", "e", GraphEdgeKind::Next),
            Ok("edge-1".to_owned())
        );
        assert!(other.accept());
        assert!(other.select_node("a"));
        assert_eq!(other.remove_edge("edge-1"), Ok(true));
        assert_eq!(other.selected_node(), Some("a"));
        assert_eq!(other.selected_edge(), None);
    }

    #[test]
    fn retarget_edge_is_atomic_and_validates_kind_and_target() {
        let mut gate = n("c", GraphNodeKind::Condition, 1);
        gate.config = cfg("{\"conditionId\":\"route-1\"}");
        let two_ends = GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                gate,
                n("a", GraphNodeKind::Task, 2),
                n("b", GraphNodeKind::Task, 3),
                n("e1", GraphNodeKind::End, 4),
                n("e2", GraphNodeKind::End, 5),
            ],
            vec![
                e("w1", "s", "c"),
                e("w2", "c", "a"),
                e("w3", "c", "b"),
                e("w4", "c", "e2"),
                e("w5", "a", "e1"),
                e("w6", "b", "e1"),
            ],
        );
        assert_eq!(two_ends.validate(), Ok(()));
        let mut editor = state(two_ends);
        assert_eq!(
            editor.retarget_edge("w6", "e2", GraphEdgeKind::Next),
            Ok(true)
        );
        assert_eq!(editor.document().edge("w6").unwrap().to, "e2");
        assert!(editor.accept());
        assert_eq!(
            editor.retarget_edge("ghost", "e2", GraphEdgeKind::Next),
            Err(GraphEditError::UnknownEdge("ghost".to_owned()))
        );
        assert_eq!(
            editor.retarget_edge("w6", "ghost", GraphEdgeKind::Next),
            Err(GraphEditError::UnknownNode("ghost".to_owned()))
        );
        let mut editor = state(branch());
        assert_eq!(
            editor.retarget_edge("e1", "c", GraphEdgeKind::Back),
            Err(GraphEditError::Rejected(
                GraphValidationError::BackTargetNotLoop("e1".to_owned())
            ))
        );
        assert_eq!(
            editor.document().edge("e1").unwrap().kind,
            GraphEdgeKind::Next
        );
        assert!(!editor.has_pending());
    }

    #[test]
    fn reorder_waits_for_owner_decision_and_rolls_back_on_reject() {
        let mut editor = state(chain());
        assert_eq!(editor.move_node_by("b", MoveDir::Earlier), Ok(true));
        assert_eq!(editor.order(), vec!["s", "b", "a", "e"]);
        assert!(editor.has_pending());
        assert!(editor.is_dirty());
        assert_eq!(
            editor.move_node_by("a", MoveDir::Later),
            Err(GraphEditError::Pending)
        );
        assert_eq!(editor.drag_to("a", 0), Err(GraphEditError::Pending));
        assert_eq!(editor.begin_link("a"), Err(GraphEditError::Pending));
        assert!(!editor.redo());
        assert!(editor.accept());
        assert!(!editor.is_dirty());
        assert_eq!(editor.drag_to("e", 0), Ok(true));
        assert_eq!(editor.order(), vec!["e", "s", "b", "a"]);
        let reason = GraphValidationError::PortMismatch("owner".to_owned());
        assert!(editor.reject(reason.clone()));
        assert_eq!(editor.order(), vec!["s", "b", "a", "e"]);
        assert_eq!(editor.error(), Some(&reason));
        assert!(!editor.has_pending());
        assert!(editor.can_undo());
        assert!(editor.undo());
        assert_eq!(editor.order(), vec!["s", "a", "b", "e"]);
        assert!(!editor.reject(reason));
        assert!(!editor.rollback());
    }

    #[test]
    fn reorder_bounds_are_noops_and_index_clamps() {
        let mut editor = state(chain());
        assert_eq!(editor.move_node_by("s", MoveDir::Earlier), Ok(false));
        assert_eq!(editor.move_node_by("e", MoveDir::Later), Ok(false));
        assert_eq!(editor.drag_to("s", 0), Ok(false));
        assert_eq!(
            editor.move_node_by("ghost", MoveDir::First),
            Err(GraphEditError::UnknownNode("ghost".to_owned()))
        );
        assert_eq!(editor.order(), vec!["s", "a", "b", "e"]);
        assert!(!editor.has_pending());
        assert_eq!(editor.drag_to("s", 99), Ok(true));
        assert_eq!(editor.order(), vec!["a", "b", "e", "s"]);
        assert!(editor.accept());
        assert_eq!(editor.move_node_by("s", MoveDir::First), Ok(true));
        assert_eq!(editor.order(), vec!["s", "a", "b", "e"]);
    }

    #[test]
    fn move_xy_validates_canvas_bounds() {
        let mut editor = state(chain());
        assert_eq!(editor.move_node_xy("a", 900, 900), Ok(true));
        assert_eq!(editor.document().node("a").unwrap().x, 900);
        assert!(editor.accept());
        assert_eq!(
            editor.move_node_xy("a", GRAPH_CANVAS_MAX + 1, 0),
            Err(GraphEditError::Rejected(
                GraphValidationError::PositionOutOfBounds("a".to_owned())
            ))
        );
        assert_eq!(editor.document().node("a").unwrap().x, 900);
        assert!(!editor.has_pending());
        assert_eq!(
            editor.move_node_xy("ghost", 0, 0),
            Err(GraphEditError::UnknownNode("ghost".to_owned()))
        );
    }

    #[test]
    fn undo_and_redo_walk_accepted_edge_history() {
        let mut editor = state(branch());
        assert!(!editor.undo());
        assert!(!editor.redo());
        assert_eq!(
            editor.connect("c", "e", GraphEdgeKind::Next),
            Ok("edge-1".to_owned())
        );
        assert!(editor.accept());
        assert_eq!(editor.document().edges.len(), 6);
        assert!(!editor.is_dirty());
        assert!(editor.undo());
        assert_eq!(editor.document().edges.len(), 5);
        assert!(editor.is_dirty());
        assert!(editor.can_redo());
        assert!(editor.redo());
        assert_eq!(editor.document().edges.len(), 6);
        assert!(editor.undo());
        assert_eq!(editor.move_node_by("b", MoveDir::Earlier), Ok(true));
        assert!(editor.accept());
        assert!(!editor.can_redo());
        assert!(!editor.redo());
        assert_eq!(editor.order(), vec!["s", "c", "b", "a", "e"]);
    }

    #[test]
    fn pending_edit_blocks_redo_and_undo_rolls_it_back() {
        let mut editor = state(branch());
        assert_eq!(
            editor.connect("c", "e", GraphEdgeKind::Next),
            Ok("edge-1".to_owned())
        );
        assert!(editor.accept());
        assert!(editor.undo());
        assert_eq!(editor.move_node_by("a", MoveDir::Earlier), Ok(true));
        assert!(editor.has_pending());
        assert!(!editor.can_redo());
        assert!(!editor.redo());
        assert!(editor.undo());
        assert_eq!(editor.order(), vec!["s", "c", "a", "b", "e"]);
        assert_eq!(editor.document().edges.len(), 5);
        assert!(!editor.has_pending());
    }

    #[test]
    fn validation_rejects_malformed_documents() {
        let mut versioned = branch();
        versioned.schema_version = 2;
        assert_eq!(
            versioned.validate(),
            Err(GraphValidationError::UnsupportedVersion(2))
        );
        let mut duplicate = branch();
        duplicate.nodes.push(n("a", GraphNodeKind::Approval, 9));
        assert_eq!(
            duplicate.validate(),
            Err(GraphValidationError::DuplicateNode("a".to_owned()))
        );
        let mut invalid_id = branch();
        invalid_id.nodes[2].id = "a b".to_owned();
        assert_eq!(
            invalid_id.validate(),
            Err(GraphValidationError::InvalidId("a b".to_owned()))
        );
        let mut dangling = branch();
        dangling.edges.push(e("e9", "c", "ghost"));
        assert_eq!(
            dangling.validate(),
            Err(GraphValidationError::UnknownNode("ghost".to_owned()))
        );
        let mut self_edge = branch();
        self_edge.edges.push(e("e9", "a", "a"));
        assert_eq!(
            self_edge.validate(),
            Err(GraphValidationError::SelfEdge("e9".to_owned()))
        );
        let mut end_source = branch();
        end_source.edges.push(e("e9", "e", "a"));
        assert_eq!(
            end_source.validate(),
            Err(GraphValidationError::EndSource("e9".to_owned()))
        );
        let mut start_target = branch();
        start_target.edges.push(e("e9", "a", "s"));
        assert_eq!(
            start_target.validate(),
            Err(GraphValidationError::StartTarget("e9".to_owned()))
        );
        let mut back_edge = branch();
        back_edge
            .edges
            .push(GraphEdgeView::new("e9", "c", "a", GraphEdgeKind::Back));
        assert_eq!(
            back_edge.validate(),
            Err(GraphValidationError::BackTargetNotLoop("e9".to_owned()))
        );
        let mut duplicate_edge = branch();
        duplicate_edge.edges.push(e("e1", "c", "e"));
        assert_eq!(
            duplicate_edge.validate(),
            Err(GraphValidationError::DuplicateEdge("e1".to_owned()))
        );
        let mut two_starts = branch();
        two_starts.nodes[3].kind = GraphNodeKind::Start;
        assert_eq!(
            two_starts.validate(),
            Err(GraphValidationError::StartCount(2))
        );
        let mut no_end = branch();
        no_end.nodes[4].kind = GraphNodeKind::Task;
        assert_eq!(no_end.validate(), Err(GraphValidationError::MissingEnd));
        let mut isolated = branch();
        isolated.nodes.push(n("z", GraphNodeKind::Task, 9));
        assert_eq!(
            isolated.validate(),
            Err(GraphValidationError::Unreachable("z".to_owned()))
        );
        let mut dead_end = branch();
        dead_end.edges.retain(|edge| edge.id != "e5");
        assert_eq!(
            dead_end.validate(),
            Err(GraphValidationError::NoPathToEnd("b".to_owned()))
        );
        let mut extra_out = branch();
        extra_out.edges.push(e("e9", "a", "b"));
        assert_eq!(
            extra_out.validate(),
            Err(GraphValidationError::PortMismatch("a".to_owned()))
        );
        let mut start_config = branch();
        start_config.nodes[0].config = cfg("{}");
        assert_eq!(
            start_config.validate(),
            Err(GraphValidationError::InvalidConfig("s".to_owned()))
        );
        let mut missing_config = branch();
        missing_config.nodes[1].config = None;
        assert_eq!(
            missing_config.validate(),
            Err(GraphValidationError::InvalidConfig("c".to_owned()))
        );
        let mut outside = branch();
        outside.nodes[2].x = GRAPH_CANVAS_MAX + 1;
        assert_eq!(
            outside.validate(),
            Err(GraphValidationError::PositionOutOfBounds("a".to_owned()))
        );
    }

    #[test]
    fn validation_rejects_a_next_cycle() {
        let mut gate = n("c", GraphNodeKind::Condition, 1);
        gate.config = cfg("{\"conditionId\":\"route-1\"}");
        let mut cycle_gate = n("b", GraphNodeKind::Condition, 3);
        cycle_gate.config = cfg("{\"conditionId\":\"route-2\"}");
        let document = GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                gate,
                n("a", GraphNodeKind::Task, 2),
                cycle_gate,
                n("e", GraphNodeKind::End, 4),
            ],
            vec![
                e("e1", "s", "c"),
                e("e2", "c", "a"),
                e("e3", "c", "e"),
                e("e4", "a", "b"),
                e("e5", "b", "a"),
                e("e6", "b", "e"),
            ],
        );
        assert_eq!(document.validate(), Err(GraphValidationError::NextCycle));
    }

    #[test]
    fn breakpoints_follow_width_and_drive_preview_width() {
        assert_eq!(
            graph_breakpoint_for_width(WIDE_MIN_WIDTH),
            GraphBreakpoint::Wide
        );
        assert_eq!(
            graph_breakpoint_for_width(WIDE_MIN_WIDTH - 1),
            GraphBreakpoint::Medium
        );
        assert_eq!(
            graph_breakpoint_for_width(MEDIUM_MIN_WIDTH),
            GraphBreakpoint::Medium
        );
        assert_eq!(
            graph_breakpoint_for_width(MEDIUM_MIN_WIDTH - 1),
            GraphBreakpoint::Compact
        );
        assert_eq!(graph_breakpoint_for_width(0), GraphBreakpoint::Compact);
        let mut editor = state(chain());
        assert_eq!(editor.breakpoint(), GraphBreakpoint::Wide);
        editor.set_breakpoint(GraphBreakpoint::Compact);
        assert_eq!(editor.width(), MEDIUM_MIN_WIDTH - 1);
        assert_eq!(editor.breakpoint(), GraphBreakpoint::Compact);
        editor.set_width(WIDE_MIN_WIDTH + 400);
        assert_eq!(editor.breakpoint(), GraphBreakpoint::Wide);
    }

    #[test]
    fn sync_replaces_base_and_revert_restores_it() {
        let mut editor = state(branch());
        assert!(editor.select_node("c"));
        assert_eq!(
            editor.connect("c", "e", GraphEdgeKind::Next),
            Ok("edge-1".to_owned())
        );
        assert!(editor.accept());
        editor.sync(chain());
        assert_eq!(editor.order(), vec!["s", "a", "b", "e"]);
        assert_eq!(editor.selected_node(), None);
        assert!(!editor.is_dirty());
        assert!(!editor.has_pending());
        assert!(!editor.can_undo());
        assert!(!editor.can_redo());
        assert_eq!(editor.begin_link("a"), Ok(true));
        assert_eq!(editor.move_node_by("b", MoveDir::First), Ok(true));
        assert!(editor.revert());
        assert_eq!(editor.order(), vec!["s", "a", "b", "e"]);
        assert_eq!(editor.link_source(), None);
        assert!(!editor.has_pending());
        assert!(!editor.can_undo());
        assert!(!editor.revert());
    }

    #[test]
    fn history_is_capped_at_max_entries() {
        let mut editor = state(chain());
        for step in 0..(GRAPH_MAX_HISTORY as u32 + 5) {
            let dir = if step % 2 == 0 {
                MoveDir::Later
            } else {
                MoveDir::Earlier
            };
            assert_eq!(editor.move_node_by("a", dir), Ok(true));
            assert!(editor.accept());
        }
        let mut undos = 0usize;
        while editor.undo() {
            undos += 1;
        }
        assert_eq!(undos, GRAPH_MAX_HISTORY);
    }

    #[test]
    fn wire_round_trip_preserves_contract_fields_and_assigns_layout() {
        let mut document = branch();
        document.nodes[2].label = Some("Review".to_owned());
        document.nodes[2].config = cfg("{\"stepId\":\"review\"}");
        let wire = document.wire();
        let restored = GraphDocumentView::from_wire(wire.clone()).expect("valid wire");
        assert_eq!(restored.validate(), Ok(()));
        assert_eq!(restored.wire(), wire);
        assert_eq!(restored.node("a").unwrap().label.as_deref(), Some("Review"));
        assert!(restored.node("s").unwrap().x < restored.node("c").unwrap().x);
        assert!(restored.node("c").unwrap().x < restored.node("a").unwrap().x);
        let mut bad = wire;
        bad.nodes.push(GraphWireNode {
            id: "a".to_owned(),
            kind: GraphNodeKind::Approval,
            label: None,
            config: None,
        });
        assert_eq!(
            GraphDocumentView::from_wire(bad),
            Err(GraphEditError::Rejected(
                GraphValidationError::DuplicateNode("a".to_owned())
            ))
        );
    }

    #[test]
    fn wire_preserves_reordered_node_order() {
        let mut editor = state(chain());
        assert_eq!(editor.move_node_by("b", MoveDir::Earlier), Ok(true));
        assert!(editor.accept());
        let wire = editor.document().wire();
        let wire_ids: Vec<&str> = wire.nodes.iter().map(|node| node.id.as_str()).collect();
        assert_eq!(wire_ids, vec!["s", "b", "a", "e"]);
        let restored = GraphDocumentView::from_wire(wire.clone()).expect("valid wire");
        assert_eq!(restored.order(), vec!["s", "b", "a", "e"]);
        assert_eq!(restored.wire(), wire);
        let mut tied = chain();
        tied.nodes[1].order = 0;
        let tied_ids: Vec<String> = tied
            .wire()
            .nodes
            .iter()
            .map(|node| node.id.clone())
            .collect();
        assert_eq!(tied_ids, vec!["a", "s", "b", "e"]);
    }

    #[test]
    fn layout_places_unreached_nodes_after_the_deepest_layer() {
        let mut document = chain();
        document.nodes.push(n("z", GraphNodeKind::Task, 9));
        let placed = graph_layout(&document.nodes, &document.edges);
        assert_eq!(placed.len(), 5);
        let x_of = |id: &str| placed.iter().find(|(found, _, _)| found == id).unwrap().1;
        assert!(x_of("s") < x_of("a"));
        assert!(x_of("a") < x_of("b"));
        assert!(x_of("b") < x_of("e"));
        assert!(x_of("e") < x_of("z"));
    }

    #[test]
    fn add_node_splices_selected_edge_and_selects_new_node() {
        let mut editor = state(branch());
        assert!(editor.select_node("c"));
        assert_eq!(
            editor.add_node("n1", GraphNodeKind::Task),
            Ok("n1".to_owned())
        );
        assert!(editor.has_pending());
        assert_eq!(editor.document().nodes.len(), 6);
        assert_eq!(editor.document().edges.len(), 6);
        assert_eq!(editor.selected_node(), Some("n1"));
        let created = editor.document().node("n1").unwrap();
        assert_eq!(created.kind, GraphNodeKind::Task);
        assert_eq!((created.x, created.y), (250, 500));
        assert!(editor.document().edge("edge-1").is_some());
        assert!(editor.accept());
        assert_eq!(editor.document().validate(), Ok(()));
        assert_eq!(editor.next_node_id(), "node-1");
        assert!(editor.undo());
        assert!(editor.document().node("n1").is_none());
        assert_eq!(editor.selected_node(), None);
        assert_eq!(editor.document().edges.len(), 5);
    }

    #[test]
    fn add_node_without_selection_splices_the_start_edge() {
        let mut editor = state(chain());
        assert_eq!(editor.next_node_id(), "node-1");
        assert_eq!(
            editor.add_node("node-1", GraphNodeKind::Approval),
            Ok("node-1".to_owned())
        );
        assert_eq!(editor.next_node_id(), "node-2");
        assert!(editor.accept());
        assert_eq!(editor.document().validate(), Ok(()));
        let created = editor.document().node("node-1").unwrap();
        assert_eq!(created.kind, GraphNodeKind::Approval);
        assert_eq!(editor.document().edges.len(), 4);
    }

    #[test]
    fn insert_node_on_edge_uses_the_named_edge() {
        let mut editor = state(branch());
        assert_eq!(
            editor.insert_node_on_edge("e4", "n9", GraphNodeKind::Approval),
            Ok("n9".to_owned())
        );
        assert!(editor.accept());
        assert_eq!(editor.document().validate(), Ok(()));
        assert_eq!(editor.selected_node(), Some("n9"));
        assert_eq!(
            editor.insert_node_on_edge("ghost", "n10", GraphNodeKind::Task),
            Err(GraphEditError::UnknownEdge("ghost".to_owned()))
        );
    }

    #[test]
    fn node_creation_rejects_invalid_kinds_ids_and_permissions() {
        let mut end_editor = state(chain());
        assert_eq!(
            end_editor.add_node("new-end", GraphNodeKind::End),
            Err(GraphEditError::Rejected(GraphValidationError::EndSource(
                "edge-2".to_owned()
            )))
        );
        assert!(end_editor.document().node("new-end").is_none());
        assert!(!end_editor.has_pending());
        let mut condition_editor = state(branch());
        assert!(condition_editor.select_node("c"));
        assert_eq!(
            condition_editor.add_node("gate", GraphNodeKind::Condition),
            Err(GraphEditError::Rejected(
                GraphValidationError::PortMismatch("gate".to_owned())
            ))
        );
        assert!(condition_editor.document().node("gate").is_none());
        let mut start_editor = state(chain());
        assert_eq!(
            start_editor.add_node("other-start", GraphNodeKind::Start),
            Err(GraphEditError::Rejected(GraphValidationError::StartCount(
                2
            )))
        );
        let mut duplicate_editor = state(chain());
        assert_eq!(
            duplicate_editor.add_node("a", GraphNodeKind::Task),
            Err(GraphEditError::Rejected(
                GraphValidationError::DuplicateNode("a".to_owned())
            ))
        );
        let mut invalid_editor = state(chain());
        assert_eq!(
            invalid_editor.add_node("a b", GraphNodeKind::Task),
            Err(GraphEditError::Rejected(GraphValidationError::InvalidId(
                "a b".to_owned()
            )))
        );
        let mut locked = GraphEditorState::new(chain(), false, 1600);
        assert_eq!(
            locked.add_node("n1", GraphNodeKind::Task),
            Err(GraphEditError::Locked)
        );
        assert_eq!(
            locked.insert_node_on_edge("e1", "n1", GraphNodeKind::Task),
            Err(GraphEditError::Locked)
        );
        let mut pending = state(chain());
        assert_eq!(pending.move_node_xy("a", 300, 500), Ok(true));
        assert_eq!(
            pending.add_node("n1", GraphNodeKind::Task),
            Err(GraphEditError::Pending)
        );
        let bare = GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                n("e", GraphNodeKind::End, 1),
            ],
            Vec::new(),
        );
        let mut anchorless = state(bare);
        assert_eq!(
            anchorless.add_node("n1", GraphNodeKind::Task),
            Err(GraphEditError::NoAnchorEdge)
        );
    }

    #[test]
    fn node_creation_stops_at_max_nodes() {
        let mut nodes = vec![n("s", GraphNodeKind::Start, 0)];
        for index in 0..510usize {
            let mut task = n(
                &format!("t{index}"),
                GraphNodeKind::Task,
                (index + 1) as u32,
            );
            task.x = 500;
            task.y = 500;
            nodes.push(task);
        }
        let mut end = n("e", GraphNodeKind::End, 511);
        end.x = 500;
        end.y = 500;
        nodes.push(end);
        let mut edges = vec![e("w0", "s", "t0")];
        for index in 0..509usize {
            edges.push(e(
                &format!("w{}", index + 1),
                &format!("t{index}"),
                &format!("t{}", index + 1),
            ));
        }
        edges.push(e("w510", "t509", "e"));
        let document = GraphDocumentView::new(nodes, edges);
        assert_eq!(document.validate(), Ok(()));
        let mut editor = state(document);
        assert_eq!(
            editor.add_node("overflow", GraphNodeKind::Task),
            Err(GraphEditError::Rejected(GraphValidationError::TooManyNodes))
        );
        assert_eq!(editor.document().nodes.len(), GRAPH_MAX_NODES);
        assert!(!editor.has_pending());
    }

    #[test]
    fn rename_node_sets_clears_and_bounds_labels() {
        let mut editor = state(chain());
        assert!(editor.select_node("a"));
        assert_eq!(editor.rename_node("a", Some("Review")), Ok(true));
        assert!(editor.has_pending());
        assert_eq!(editor.selected_node(), Some("a"));
        assert!(editor.accept());
        assert_eq!(
            editor.document().node("a").unwrap().label.as_deref(),
            Some("Review")
        );
        assert_eq!(editor.rename_node("a", Some("Review")), Ok(false));
        assert!(!editor.has_pending());
        assert_eq!(
            editor.rename_node("a", Some("")),
            Err(GraphEditError::Rejected(
                GraphValidationError::InvalidLabel("a".to_owned())
            ))
        );
        let long_label = "x".repeat(GRAPH_MAX_LABEL_CHARS + 1);
        assert_eq!(
            editor.rename_node("a", Some(&long_label)),
            Err(GraphEditError::Rejected(
                GraphValidationError::InvalidLabel("a".to_owned())
            ))
        );
        assert_eq!(
            editor.document().node("a").unwrap().label.as_deref(),
            Some("Review")
        );
        assert_eq!(editor.rename_node("a", None), Ok(true));
        assert!(editor.accept());
        assert_eq!(editor.document().node("a").unwrap().label, None);
        assert_eq!(editor.selected_node(), Some("a"));
        assert_eq!(
            editor.rename_node("ghost", Some("Review")),
            Err(GraphEditError::UnknownNode("ghost".to_owned()))
        );
        let mut locked = GraphEditorState::new(chain(), false, 1600);
        assert_eq!(
            locked.rename_node("a", Some("Review")),
            Err(GraphEditError::Locked)
        );
        let mut pending = state(chain());
        assert_eq!(pending.rename_node("a", Some("Review")), Ok(true));
        assert_eq!(
            pending.rename_node("a", Some("Other")),
            Err(GraphEditError::Pending)
        );
    }

    #[test]
    fn parameter_only_edits_after_accept_require_new_confirmation() {
        let mut editor = state(chain());
        assert_eq!(editor.rename_node("a", Some("Review")), Ok(true));
        assert!(editor.accept());
        assert!(!editor.has_pending());
        assert!(!editor.is_dirty());
        assert_eq!(editor.rename_node("a", Some("Approved")), Ok(true));
        assert!(editor.has_pending());
        assert!(editor.is_dirty());
        assert_eq!(editor.document().nodes.len(), 4);
        assert_eq!(editor.document().edges.len(), 3);
        assert_eq!(
            editor.document().node("a").unwrap().label.as_deref(),
            Some("Approved")
        );
        assert!(editor.accept());
        assert!(!editor.has_pending());
        assert!(!editor.is_dirty());
        assert_eq!(editor.move_node_by("b", MoveDir::Earlier), Ok(true));
        assert!(editor.has_pending());
        assert!(editor.is_dirty());
        assert_eq!(editor.order(), vec!["s", "b", "a", "e"]);
        assert!(editor.accept());
        assert!(!editor.is_dirty());
        assert_eq!(editor.move_node_xy("a", 900, 900), Ok(true));
        assert!(editor.has_pending());
        assert!(editor.is_dirty());
        let node = editor.document().node("a").unwrap();
        assert_eq!((node.x, node.y), (900, 900));
        assert!(editor.rollback());
        assert!(!editor.has_pending());
        assert!(!editor.is_dirty());
        assert_eq!(
            editor.document().node("a").unwrap().label.as_deref(),
            Some("Approved")
        );
        assert_eq!(editor.order(), vec!["s", "b", "a", "e"]);
    }

    #[test]
    fn remove_node_shortcuts_chain_and_moves_focus_to_predecessor() {
        let mut editor = state(chain());
        assert!(editor.select_node("a"));
        assert_eq!(editor.remove_node("a"), Ok(true));
        assert!(editor.has_pending());
        assert!(editor.document().node("a").is_none());
        assert_eq!(editor.document().edges.len(), 2);
        assert!(
            editor
                .document()
                .edges
                .iter()
                .any(|edge| edge.from == "s" && edge.to == "b" && edge.kind == GraphEdgeKind::Next)
        );
        assert_eq!(editor.selected_node(), Some("s"));
        assert!(editor.accept());
        assert_eq!(editor.document().validate(), Ok(()));
        assert!(editor.undo());
        assert!(editor.document().node("a").is_some());
        assert_eq!(
            editor.remove_node("ghost"),
            Err(GraphEditError::UnknownNode("ghost".to_owned()))
        );
    }

    #[test]
    fn remove_node_without_shortcut_is_rejected_without_touching_document() {
        let mut editor = state(branch());
        assert_eq!(
            editor.remove_node("c"),
            Err(GraphEditError::Rejected(
                GraphValidationError::PortMismatch("s".to_owned())
            ))
        );
        assert!(editor.document().node("c").is_some());
        assert_eq!(editor.document().edges.len(), 5);
        assert!(!editor.has_pending());
        let mut start_editor = state(chain());
        assert_eq!(
            start_editor.remove_node("s"),
            Err(GraphEditError::Rejected(GraphValidationError::StartCount(
                0
            )))
        );
        let mut end_editor = state(chain());
        assert_eq!(
            end_editor.remove_node("e"),
            Err(GraphEditError::Rejected(GraphValidationError::MissingEnd))
        );
        let mut locked = GraphEditorState::new(chain(), false, 1600);
        assert_eq!(locked.remove_node("a"), Err(GraphEditError::Locked));
        let mut pending = state(chain());
        assert_eq!(pending.move_node_xy("a", 300, 500), Ok(true));
        assert_eq!(pending.remove_node("a"), Err(GraphEditError::Pending));
    }

    #[test]
    fn remove_node_rewires_loop_entry_and_exit() {
        let mut editor = state(looped());
        assert_eq!(editor.remove_node("l"), Ok(true));
        assert!(editor.accept());
        assert_eq!(editor.document().validate(), Ok(()));
        assert_eq!(editor.document().nodes.len(), 4);
        assert_eq!(editor.document().edges.len(), 4);
        assert_eq!(editor.selected_node(), Some("t"));
        let mut task_editor = state(looped());
        assert_eq!(
            task_editor.remove_node("t"),
            Err(GraphEditError::Rejected(
                GraphValidationError::PortMismatch("c".to_owned())
            ))
        );
        assert!(task_editor.document().node("t").is_some());
        assert!(!task_editor.has_pending());
    }

    #[test]
    fn remove_node_preserves_surviving_selection_and_falls_back_when_it_dies() {
        let mut by_node = state(chain());
        assert!(by_node.select_node("b"));
        assert_eq!(by_node.remove_node("a"), Ok(true));
        assert_eq!(by_node.selected_node(), Some("b"));
        assert_eq!(by_node.selected_edge(), None);
        let mut by_edge = state(chain());
        assert!(by_edge.select_edge("e3"));
        assert_eq!(by_edge.remove_node("a"), Ok(true));
        assert_eq!(by_edge.selected_edge(), Some("e3"));
        assert_eq!(by_edge.selected_node(), None);
        let mut dying_edge = state(chain());
        assert!(dying_edge.select_edge("e2"));
        assert_eq!(dying_edge.remove_node("a"), Ok(true));
        assert_eq!(dying_edge.selected_edge(), None);
        assert_eq!(dying_edge.selected_node(), Some("s"));
        let mut linked = state(chain());
        assert_eq!(linked.begin_link("a"), Ok(true));
        assert!(linked.select_node("b"));
        assert_eq!(linked.remove_node("a"), Ok(true));
        assert_eq!(linked.link_source(), None);
        assert_eq!(linked.selected_node(), Some("b"));
    }

    #[test]
    fn pointer_drag_points_scale_and_clamp_to_canvas() {
        assert_eq!(
            clamped_drag_point((500.0, 500.0), (100.0, 0.0), 500.0),
            (700.0, 500.0)
        );
        assert_eq!(
            clamped_drag_point((500.0, 500.0), (-10_000.0, 0.0), 500.0),
            (0.0, 500.0)
        );
        assert_eq!(
            clamped_drag_point((500.0, 500.0), (0.0, 10_000.0), 250.0),
            (500.0, 1000.0)
        );
        assert_eq!(
            clamped_drag_point((10.0, 10.0), (5.0, 5.0), 0.0),
            (10.0, 10.0)
        );
        assert_eq!(
            clamped_drag_point((500.0, 500.0), (f64::NAN, 0.0), 500.0),
            (500.0, 500.0)
        );
        let mut drag = GraphDrag {
            id: "a".to_owned(),
            pointer_id: 7,
            last_x: 100.0,
            last_y: 100.0,
            x: 500.4,
            y: 500.5,
            canvas_px: 1000.0,
        };
        assert_eq!(drag.point(), (500, 501));
        drag.apply_move(150.0, 90.0);
        assert_eq!(drag.point(), (550, 491));
        drag.apply_move(1150.0, 90.0);
        assert_eq!(drag.point(), (1000, 491));
        let target = clamped_drag_point((500.0, 500.0), (200.0, -100.0), 1000.0);
        let mut editor = state(chain());
        assert_eq!(
            editor.move_node_xy("a", canvas_unit(target.0), canvas_unit(target.1)),
            Ok(true)
        );
        let node = editor.document().node("a").unwrap();
        assert_eq!((node.x, node.y), (700, 400));
    }

    #[test]
    fn pointer_cancel_and_lost_capture_clear_drag_without_commit() {
        assert!(drag_button_ok(Some(MouseButton::Primary), true));
        assert!(drag_button_ok(None, true));
        assert!(!drag_button_ok(Some(MouseButton::Secondary), true));
        assert!(!drag_button_ok(Some(MouseButton::Primary), false));
        assert!(!drag_button_ok(None, false));
        let mut editor = state(chain());
        let start = editor.document().node("a").unwrap();
        let start_xy = (start.x, start.y);
        let mut drag = Some(GraphDrag {
            id: "a".to_owned(),
            pointer_id: 7,
            last_x: 100.0,
            last_y: 100.0,
            x: 500.0,
            y: 500.0,
            canvas_px: 1000.0,
        });
        assert!(!move_drag_for_pointer(&mut drag, 9, 200.0, 100.0));
        assert!(move_drag_for_pointer(&mut drag, 7, 150.0, 90.0));
        assert_eq!(drag.as_ref().unwrap().point(), (550, 490));
        assert_eq!(take_drag_for_pointer(&mut drag, 9), None);
        assert!(drag.is_some());
        let cancelled = take_drag_for_pointer(&mut drag, 7).unwrap();
        assert_eq!(cancelled.point(), (550, 490));
        assert!(drag.is_none());
        let node = editor.document().node("a").unwrap();
        assert_eq!((node.x, node.y), start_xy);
        assert!(!move_drag_for_pointer(&mut drag, 7, 300.0, 90.0));
        assert_eq!(take_drag_for_pointer(&mut drag, 7), None);
        drag = Some(GraphDrag {
            id: "a".to_owned(),
            pointer_id: 7,
            last_x: 300.0,
            last_y: 90.0,
            x: 550.0,
            y: 490.0,
            canvas_px: 1000.0,
        });
        let finished = take_drag_for_pointer(&mut drag, 7).unwrap();
        let (target_x, target_y) = finished.point();
        assert_eq!(editor.move_node_xy("a", target_x, target_y), Ok(true));
        let node = editor.document().node("a").unwrap();
        assert_eq!((node.x, node.y), (550, 490));
        assert_eq!(take_drag_for_pointer(&mut drag, 7), None);
    }

    #[test]
    fn shortcut_keys_map_to_undo_redo_and_delete() {
        let key_z = Key::Character("z".to_owned());
        let key_upper_z = Key::Character("Z".to_owned());
        let key_y = Key::Character("y".to_owned());
        assert_eq!(
            shortcut_action(&key_z, Modifiers::CONTROL),
            Some(GraphShortcut::Undo)
        );
        assert_eq!(
            shortcut_action(&key_z, Modifiers::META),
            Some(GraphShortcut::Undo)
        );
        assert_eq!(
            shortcut_action(&key_z, Modifiers::CONTROL | Modifiers::SHIFT),
            Some(GraphShortcut::Redo)
        );
        assert_eq!(
            shortcut_action(&key_upper_z, Modifiers::CONTROL | Modifiers::SHIFT),
            Some(GraphShortcut::Redo)
        );
        assert_eq!(
            shortcut_action(&key_y, Modifiers::CONTROL),
            Some(GraphShortcut::Redo)
        );
        assert_eq!(shortcut_action(&key_z, Modifiers::empty()), None);
        assert_eq!(
            shortcut_action(&Key::Named(NamedKey::Delete), Modifiers::empty()),
            Some(GraphShortcut::Delete)
        );
        assert_eq!(
            shortcut_action(&Key::Named(NamedKey::Backspace), Modifiers::empty()),
            Some(GraphShortcut::Delete)
        );
        assert_eq!(
            shortcut_action(&Key::Named(NamedKey::Enter), Modifiers::CONTROL),
            None
        );
    }

    #[test]
    fn tile_keyboard_actions_keep_focus_target_on_acted_tile() {
        let mut editor = state(chain());
        assert_eq!(editor.move_node_by("b", MoveDir::Later), Ok(true));
        assert_eq!(
            acted_focus_target(&editor, "b").as_deref(),
            Some("graph-node-b")
        );
        assert!(editor.accept());
        assert!(editor.undo());
        assert_eq!(
            acted_focus_target(&editor, "b").as_deref(),
            Some("graph-node-b")
        );
        assert!(editor.redo());
        assert_eq!(
            acted_focus_target(&editor, "b").as_deref(),
            Some("graph-node-b")
        );
        assert!(editor.select_node("a"));
        assert!(editor.undo());
        assert_eq!(
            acted_focus_target(&editor, "b").as_deref(),
            Some("graph-node-b")
        );
        let mut linking = state(branch());
        assert_eq!(linking.begin_link("c"), Ok(true));
        assert!(linking.complete_link("e", GraphEdgeKind::Next).is_ok());
        assert_eq!(
            acted_focus_target(&linking, "e").as_deref(),
            Some("graph-node-e")
        );
        let mut deleting = state(chain());
        assert!(deleting.select_node("b"));
        assert_eq!(deleting.remove_node("b"), Ok(true));
        assert_eq!(
            acted_focus_target(&deleting, "b").as_deref(),
            Some("graph-node-a")
        );
        assert_eq!(acted_focus_target(&state(chain()), "ghost"), None);
    }

    #[test]
    fn keyboard_undo_walks_node_creation_history() {
        let mut editor = state(chain());
        assert_eq!(
            editor.add_node("node-1", GraphNodeKind::Task),
            Ok("node-1".to_owned())
        );
        assert!(editor.accept());
        assert_eq!(editor.rename_node("node-1", Some("Step")), Ok(true));
        assert!(editor.accept());
        assert!(editor.undo());
        assert_eq!(editor.document().node("node-1").unwrap().label, None);
        assert!(editor.undo());
        assert!(editor.document().node("node-1").is_none());
        assert!(editor.redo());
        assert!(editor.document().node("node-1").is_some());
    }

    #[test]
    fn graph_debugger_editor_steps_on_projection_and_drops_trace_on_revocation() {
        let held = held();
        let mut live = Live::start(
            editor_root,
            EditorRootProps {
                held: held.clone(),
                initial: EditorPayload {
                    document: first(),
                    can_edit: true,
                    preview_width: 1600,
                },
            },
            held,
        );
        assert!(!live.text().contains("Simulation debugger"));
        live.click("Simulate graph");
        live.click("Step");
        assert!(live.text().contains("Step 1 of 256"), "{}", live.text());
        live.click("Close simulation");
        live.click("Simulate graph");
        assert!(live.text().contains("Step 0 of 256"));
        live.click("Continue");
        assert!(live.text().contains("Status: Finished"), "{}", live.text());
        live.set(EditorPayload {
            document: first(),
            can_edit: false,
            preview_width: 1600,
        });
        assert!(!live.text().contains("Simulate graph"));
        assert!(!live.text().contains("Simulation debugger"));
        assert!(!live.text().contains("Status: Finished"));
    }

    #[test]
    fn editor_mount_renders_synthetic_document_and_adds_node() {
        let held = held();
        let mut live = Live::start(
            editor_root,
            EditorRootProps {
                held: held.clone(),
                initial: EditorPayload {
                    document: first(),
                    can_edit: true,
                    preview_width: 1600,
                },
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("Alpha stage"), "{text}");
        assert!(text.contains("Beta stage"), "{text}");
        assert!(text.contains("1600px"), "{text}");
        assert!(text.contains("Add task"), "{text}");
        assert!(!text.contains("Read-only"), "{text}");
        live.click("Add task");
        let text = live.text();
        assert!(text.contains("node-1"), "{text}");
        assert!(text.contains("Label for node-1"), "{text}");
        assert!(text.contains("Accept"), "{text}");
    }

    #[test]
    fn editor_props_rerender_replaces_document_width_and_revokes_editing() {
        let held = held();
        let mut live = Live::start(
            editor_root,
            EditorRootProps {
                held: held.clone(),
                initial: EditorPayload {
                    document: first(),
                    can_edit: true,
                    preview_width: 1600,
                },
            },
            held,
        );
        live.click("Add task");
        assert!(live.text().contains("node-1"), "{}", live.text());
        live.set(EditorPayload {
            document: second(),
            can_edit: true,
            preview_width: 400,
        });
        let text = live.text();
        assert!(text.contains("Charlie stage"), "{text}");
        assert!(text.contains("Delta stage"), "{text}");
        assert!(text.contains("400px"), "{text}");
        assert!(!text.contains("1600px"), "{text}");
        assert!(!text.contains("Alpha stage"), "{text}");
        assert!(!text.contains("Beta stage"), "{text}");
        assert!(!text.contains("node-1"), "{text}");
        assert!(!text.contains("Label for node-1"), "{text}");
        assert!(text.contains("Add task"), "{text}");
        live.set(EditorPayload {
            document: second(),
            can_edit: false,
            preview_width: 400,
        });
        let text = live.text();
        assert!(text.contains("Read-only"), "{text}");
        assert!(text.contains("Charlie stage"), "{text}");
        assert!(!text.contains("Add task"), "{text}");
        assert!(!text.contains("Undo"), "{text}");
        live.set(EditorPayload {
            document: first(),
            can_edit: false,
            preview_width: 400,
        });
        let text = live.text();
        assert!(text.contains("Alpha stage"), "{text}");
        assert!(text.contains("Read-only"), "{text}");
        assert!(!text.contains("Charlie stage"), "{text}");
        assert!(!text.contains("Delta stage"), "{text}");
    }

    #[test]
    fn editor_adds_parallel_branches_from_selected_connection() {
        let held = held();
        let mut live = Live::start(
            editor_root,
            EditorRootProps {
                held: held.clone(),
                initial: EditorPayload {
                    document: first(),
                    can_edit: true,
                    preview_width: 1600,
                },
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("Add parallel branches"), "{text}");
        assert!(!text.contains("Add split"), "{text}");
        assert!(!text.contains("Add join"), "{text}");
        assert!(live.button_disabled("Add parallel branches"));
        live.click("a to b · Next");
        assert!(!live.button_disabled("Add parallel branches"));
        live.click("Add parallel branches");
        let text = live.text();
        assert!(text.contains("node-1"), "{text}");
        assert!(text.contains("Label for node-1"), "{text}");
        assert!(text.contains("Accept"), "{text}");
    }

    #[test]
    fn rename_text_survives_rejection_and_the_following_edit_applies() {
        let held = held();
        let mut live = Live::start(
            editor_root,
            EditorRootProps {
                held: held.clone(),
                initial: EditorPayload {
                    document: first(),
                    can_edit: true,
                    preview_width: 1600,
                },
            },
            held,
        );
        live.click("Add task");
        live.click("Accept");
        live.type_input("Node label for node-1", "   ");
        live.click("Rename");
        assert_eq!(live.input_value("Node label for node-1"), "   ");
        assert!(
            live.text().contains("invalid label for: node-1"),
            "{}",
            live.text()
        );
        live.type_input("Node label for node-1", "Gamma stage");
        live.click("Rename");
        assert_eq!(live.input_value("Node label for node-1"), "Gamma stage");
        assert!(live.text().contains("Accept"), "{}", live.text());
    }

    #[test]
    fn inspector_rebinds_to_the_next_selected_node_label() {
        let held = held();
        let mut live = Live::start(
            editor_root,
            EditorRootProps {
                held: held.clone(),
                initial: EditorPayload {
                    document: first(),
                    can_edit: true,
                    preview_width: 1600,
                },
            },
            held,
        );
        live.pointer("pointerdown", "graph-node-a");
        live.pointer("pointerup", "graph-node-a");
        live.type_input("Node label for a", "Typed draft");
        live.click("a to b · Next");
        assert!(!live.text().contains("Label for a"), "{}", live.text());
        live.pointer("pointerdown", "graph-node-b");
        assert_eq!(live.input_value("Node label for b"), "Beta stage");
    }

    #[test]
    fn pointer_click_selects_node_through_mouse_data() {
        let held = held();
        let mut live = Live::start(
            editor_root,
            EditorRootProps {
                held: held.clone(),
                initial: EditorPayload {
                    document: first(),
                    can_edit: true,
                    preview_width: 1600,
                },
            },
            held,
        );
        live.pointer("click", "graph-node-a");
        assert_eq!(live.input_value("Node label for a"), "Alpha stage");
    }

    #[test]
    fn document_sync_clears_an_active_canvas_drag_without_committing_it() {
        let held = held();
        let mut live = Live::start(
            editor_root,
            EditorRootProps {
                held: held.clone(),
                initial: EditorPayload {
                    document: first(),
                    can_edit: true,
                    preview_width: 1600,
                },
            },
            held,
        );
        live.pointer("pointerdown", "graph-node-a");
        live.set(EditorPayload {
            document: second(),
            can_edit: true,
            preview_width: 1600,
        });
        live.pointer("pointerup", "graph-editor-canvas");
        let text = live.text();
        assert!(text.contains("Charlie stage"), "{text}");
        assert!(!text.contains("Accept"), "{text}");
    }

    #[test]
    fn lock_transition_clears_an_active_canvas_drag_without_committing_it() {
        let held = held();
        let mut live = Live::start(
            editor_root,
            EditorRootProps {
                held: held.clone(),
                initial: EditorPayload {
                    document: first(),
                    can_edit: true,
                    preview_width: 1600,
                },
            },
            held,
        );
        live.pointer("pointerdown", "graph-node-a");
        let dragged = live.class_of("graph-node-a");
        assert!(dragged.contains("graph-editor-node-drag"), "{dragged}");
        live.set(EditorPayload {
            document: first(),
            can_edit: false,
            preview_width: 1600,
        });
        let locked_class = live.class_of("graph-node-a");
        assert!(
            !locked_class.contains("graph-editor-node-drag"),
            "{locked_class}"
        );
        live.pointer("pointerup", "graph-editor-canvas");
        let text = live.text();
        assert!(text.contains("Read-only"), "{text}");
        assert!(!text.contains("Accept"), "{text}");
    }

    #[test]
    fn move_rejection_preserves_edge_identity_and_keeps_the_following_edit() {
        let mut editor = state(chain());
        let edges = editor.document().edges.clone();
        assert_eq!(editor.move_node_xy("b", 900, 900), Ok(true));
        assert_eq!(editor.document().edges, edges);
        assert!(editor.reject(GraphValidationError::PortMismatch("owner".to_owned())));
        assert_eq!(editor.document().edges, edges);
        assert_eq!(editor.move_node_by("b", MoveDir::Earlier), Ok(true));
        assert_eq!(editor.document().edges, edges);
        assert!(editor.accept());
        assert_eq!(editor.document().edges, edges);
        assert_eq!(editor.order(), vec!["s", "b", "a", "e"]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn mount_data() -> std::rc::Rc<dioxus::html::MountedData> {
        std::rc::Rc::new(dioxus::html::MountedData::new(()))
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn forget_focus_mounts_drops_deleted_handle_and_its_pending_request() {
        let cell = std::rc::Rc::new(std::cell::Cell::new(1u64));
        let mut mounts = FocusMounts {
            mounted: HashMap::new(),
            pending: Some(("graph-node-a".to_owned(), cell, 1)),
            ..FocusMounts::default()
        };
        mounts
            .mounted
            .insert("graph-node-a".to_owned(), mount_data());
        mounts
            .mounted
            .insert("graph-node-b".to_owned(), mount_data());
        forget_focus_mounts(&mut mounts, &["graph-node-a"]);
        assert!(!mounts.mounted.contains_key("graph-node-a"));
        assert!(mounts.mounted.contains_key("graph-node-b"));
        assert!(mounts.pending.is_none());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn evict_mount_only_drops_the_stale_handle_it_failed_on() {
        let first = mount_data();
        let second = mount_data();
        let mut mounts = FocusMounts::default();
        mounts
            .mounted
            .insert("graph-node-a".to_owned(), second.clone());
        assert!(!evict_mount(&mut mounts, "graph-node-a", &first));
        assert!(mounts.mounted.contains_key("graph-node-a"));
        assert!(evict_mount(&mut mounts, "graph-node-a", &second));
        assert!(mounts.mounted.is_empty());
    }
}
