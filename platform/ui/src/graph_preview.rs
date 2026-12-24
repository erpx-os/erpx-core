use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use dioxus::prelude::*;

use crate::graph_editor::{
    validate_graph, GraphDocumentView, GraphEdgeKind, GraphEdgeView, GraphNodeKind, GraphNodeView,
    GraphValidationError, GraphWireDocument, GRAPH_MAX_ID_CHARS,
};

pub const MAX_TRACE_STEPS: usize = 64;
pub const MAX_NODE_VISITS: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PreviewAuthority {
    Viewer,
    Editor,
    Publisher,
}

impl PreviewAuthority {
    pub fn label(self) -> &'static str {
        match self {
            Self::Viewer => "Viewer",
            Self::Editor => "Editor",
            Self::Publisher => "Publisher",
        }
    }

    pub fn can_publish(self) -> bool {
        self == Self::Publisher
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphRevision {
    pub graph_id: String,
    pub version: u64,
    pub document: GraphDocumentView,
}

impl GraphRevision {
    pub fn new(graph_id: impl Into<String>, version: u64, document: GraphDocumentView) -> Self {
        Self {
            graph_id: graph_id.into(),
            version,
            document,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphPreviewError {
    Forbidden,
    Stale { expected: u64, actual: u64 },
    InvalidGraph(GraphValidationError),
    InvalidRevision(String),
    NoChanges,
    NoPrevious,
    Port(String),
}

fn stale_copy(expected: u64, actual: u64) -> String {
    if expected == actual {
        format!(
            "The published revision has changed since this preview (version {expected}). Rebase before continuing."
        )
    } else {
        format!(
            "This preview is based on version {expected}, but version {actual} is now published. Rebase before continuing."
        )
    }
}

fn stale_banner_copy(expected: u64, actual: u64) -> String {
    format!("Stale preview: {}", stale_copy(expected, actual))
}

pub fn graph_preview_error_copy(error: &GraphPreviewError) -> String {
    match error {
        GraphPreviewError::Forbidden => {
            "Your role cannot publish or roll back graph revisions.".to_owned()
        }
        GraphPreviewError::Stale { expected, actual } => stale_copy(*expected, *actual),
        GraphPreviewError::InvalidGraph(inner) => format!("{inner}"),
        GraphPreviewError::InvalidRevision(message) => message.clone(),
        GraphPreviewError::NoChanges => "The candidate matches the published revision.".to_owned(),
        GraphPreviewError::NoPrevious => "There is no earlier revision to roll back to.".to_owned(),
        GraphPreviewError::Port(message) => message.clone(),
    }
}

impl fmt::Display for GraphPreviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", graph_preview_error_copy(self))
    }
}

impl std::error::Error for GraphPreviewError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishIntent {
    pub graph_id: String,
    pub expected_version: u64,
    pub document: GraphWireDocument,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RollbackIntent {
    pub graph_id: String,
    pub expected_version: u64,
    pub target_version: u64,
    pub document: GraphWireDocument,
}

pub trait GraphPreviewPort: Send + Sync {
    fn publish(&self, intent: &PublishIntent) -> Result<GraphRevision, GraphPreviewError>;
    fn rollback(&self, intent: &RollbackIntent) -> Result<GraphRevision, GraphPreviewError>;
}

#[derive(Clone)]
pub struct GraphPreviewPortHandle(pub Arc<dyn GraphPreviewPort>);

impl PartialEq for GraphPreviewPortHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffStatus {
    Added,
    Removed,
    Changed,
}

impl DiffStatus {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Added => "+",
            Self::Removed => "-",
            Self::Changed => "~",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Changed => "changed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphNodeDiff {
    pub id: String,
    pub status: DiffStatus,
    pub fields: Vec<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphEdgeDiff {
    pub id: String,
    pub status: DiffStatus,
    pub fields: Vec<&'static str>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphDiff {
    pub nodes: Vec<GraphNodeDiff>,
    pub edges: Vec<GraphEdgeDiff>,
}

impl GraphDiff {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.edges.is_empty()
    }
}

pub fn diff_graphs(base: &GraphDocumentView, candidate: &GraphDocumentView) -> GraphDiff {
    let mut node_ids: Vec<&str> = base
        .nodes
        .iter()
        .map(|node| node.id.as_str())
        .chain(candidate.nodes.iter().map(|node| node.id.as_str()))
        .collect();
    node_ids.sort_unstable();
    node_ids.dedup();
    let mut nodes: Vec<GraphNodeDiff> = Vec::new();
    for id in &node_ids {
        let before = base.node(id);
        let after = candidate.node(id);
        match (before, after) {
            (None, Some(_)) => nodes.push(GraphNodeDiff {
                id: (*id).to_owned(),
                status: DiffStatus::Added,
                fields: Vec::new(),
            }),
            (Some(_), None) => nodes.push(GraphNodeDiff {
                id: (*id).to_owned(),
                status: DiffStatus::Removed,
                fields: Vec::new(),
            }),
            (Some(old), Some(new)) => {
                let mut fields: Vec<&'static str> = Vec::new();
                if old.kind != new.kind {
                    fields.push("kind");
                }
                if old.label != new.label {
                    fields.push("label");
                }
                if old.config != new.config {
                    fields.push("config");
                }
                if old.order != new.order {
                    fields.push("order");
                }
                if old.x != new.x || old.y != new.y {
                    fields.push("position");
                }
                if !fields.is_empty() {
                    nodes.push(GraphNodeDiff {
                        id: (*id).to_owned(),
                        status: DiffStatus::Changed,
                        fields,
                    });
                }
            }
            (None, None) => {}
        }
    }
    let mut edge_ids: Vec<&str> = base
        .edges
        .iter()
        .map(|edge| edge.id.as_str())
        .chain(candidate.edges.iter().map(|edge| edge.id.as_str()))
        .collect();
    edge_ids.sort_unstable();
    edge_ids.dedup();
    let mut edges: Vec<GraphEdgeDiff> = Vec::new();
    for id in &edge_ids {
        let before = base.edges.iter().find(|edge| edge.id == *id);
        let after = candidate.edges.iter().find(|edge| edge.id == *id);
        match (before, after) {
            (None, Some(_)) => edges.push(GraphEdgeDiff {
                id: (*id).to_owned(),
                status: DiffStatus::Added,
                fields: Vec::new(),
            }),
            (Some(_), None) => edges.push(GraphEdgeDiff {
                id: (*id).to_owned(),
                status: DiffStatus::Removed,
                fields: Vec::new(),
            }),
            (Some(old), Some(new)) => {
                let mut fields: Vec<&'static str> = Vec::new();
                if old.from != new.from {
                    fields.push("from");
                }
                if old.to != new.to {
                    fields.push("to");
                }
                if old.kind != new.kind {
                    fields.push("kind");
                }
                if old.label != new.label {
                    fields.push("label");
                }
                if old.config != new.config {
                    fields.push("config");
                }
                if !fields.is_empty() {
                    edges.push(GraphEdgeDiff {
                        id: (*id).to_owned(),
                        status: DiffStatus::Changed,
                        fields,
                    });
                }
            }
            (None, None) => {}
        }
    }
    GraphDiff { nodes, edges }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceStep {
    pub node_id: String,
    pub kind: GraphNodeKind,
    pub via_edge: Option<String>,
    pub visit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TraceOutcome {
    ReachedEnd,
    LoopBound,
    Stuck(String),
    StepLimit,
    Invalid,
    Incomplete(String),
}

impl TraceOutcome {
    pub fn label(&self) -> String {
        match self {
            Self::ReachedEnd => "Reached the end node.".to_owned(),
            Self::LoopBound => "Stopped at the synthetic loop bound.".to_owned(),
            Self::Stuck(id) => format!("Stopped at {id} with no outgoing connection."),
            Self::StepLimit => "Stopped at the synthetic step limit.".to_owned(),
            Self::Invalid => "No trace: the graph is invalid.".to_owned(),
            Self::Incomplete(id) => format!(
                "Stopped at {id}: split/join barriers are unsupported by the synthetic trace, so the remaining branches are incomplete."
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphTrace {
    pub steps: Vec<TraceStep>,
    pub outcome: TraceOutcome,
}

pub fn synthetic_trace(document: &GraphDocumentView) -> GraphTrace {
    if validate_graph(document).is_err() {
        return GraphTrace {
            steps: Vec::new(),
            outcome: TraceOutcome::Invalid,
        };
    }
    let Some(start) = document
        .nodes
        .iter()
        .find(|node| node.kind == GraphNodeKind::Start)
    else {
        return GraphTrace {
            steps: Vec::new(),
            outcome: TraceOutcome::Invalid,
        };
    };
    let mut steps: Vec<TraceStep> = Vec::new();
    let mut visits: HashMap<String, u32> = HashMap::new();
    let mut current: String = start.id.clone();
    let mut via: Option<String> = None;
    let outcome = loop {
        let visit = {
            let entry = visits.entry(current.clone()).or_default();
            *entry += 1;
            *entry
        };
        if visit > MAX_NODE_VISITS {
            break TraceOutcome::LoopBound;
        }
        let Some(node) = document.node(&current) else {
            break TraceOutcome::Stuck(current.clone());
        };
        steps.push(TraceStep {
            node_id: current.clone(),
            kind: node.kind,
            via_edge: via.clone(),
            visit,
        });
        if matches!(node.kind, GraphNodeKind::Split | GraphNodeKind::Join) {
            break TraceOutcome::Incomplete(current.clone());
        }
        if node.kind == GraphNodeKind::End {
            break TraceOutcome::ReachedEnd;
        }
        let mut outgoing: Vec<&GraphEdgeView> = document
            .edges
            .iter()
            .filter(|edge| edge.from == current)
            .collect();
        outgoing.sort_by(|a, b| a.id.cmp(&b.id));
        let next = outgoing
            .iter()
            .find(|edge| edge.kind == GraphEdgeKind::Next)
            .or_else(|| outgoing.first());
        match next {
            Some(edge) => {
                via = Some(edge.id.clone());
                current = edge.to.clone();
            }
            None => break TraceOutcome::Stuck(current.clone()),
        }
        if steps.len() >= MAX_TRACE_STEPS {
            break TraceOutcome::StepLimit;
        }
    };
    GraphTrace { steps, outcome }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ApprovalImpactKind {
    Added,
    Removed,
    Changed,
    NewlyRequired,
    Bypassed,
}

impl ApprovalImpactKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Changed => "changed",
            Self::NewlyRequired => "newly required",
            Self::Bypassed => "bypassed in the synthetic trace",
        }
    }

    fn rank(self) -> u32 {
        match self {
            Self::Added => 0,
            Self::Removed => 1,
            Self::Changed => 2,
            Self::NewlyRequired => 3,
            Self::Bypassed => 4,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalImpact {
    pub node_id: String,
    pub kind: ApprovalImpactKind,
}

fn traced_approvals(trace: &GraphTrace) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for step in &trace.steps {
        if step.kind == GraphNodeKind::Approval && seen.insert(step.node_id.clone()) {
            out.push(step.node_id.clone());
        }
    }
    out
}

fn same_approval_gate(a: &GraphNodeView, b: &GraphNodeView) -> bool {
    a.kind == b.kind && a.label == b.label && a.config == b.config
}

fn record_impact(
    recorded: &mut HashSet<(String, ApprovalImpactKind)>,
    impacts: &mut Vec<ApprovalImpact>,
    node_id: &str,
    kind: ApprovalImpactKind,
) {
    if recorded.insert((node_id.to_owned(), kind)) {
        impacts.push(ApprovalImpact {
            node_id: node_id.to_owned(),
            kind,
        });
    }
}

pub fn approval_impacts(
    base: &GraphDocumentView,
    candidate: &GraphDocumentView,
) -> Vec<ApprovalImpact> {
    let mut impacts: Vec<ApprovalImpact> = Vec::new();
    let mut recorded: HashSet<(String, ApprovalImpactKind)> = HashSet::new();
    for node in &candidate.nodes {
        if node.kind != GraphNodeKind::Approval {
            continue;
        }
        match base.node(&node.id) {
            None => record_impact(
                &mut recorded,
                &mut impacts,
                &node.id,
                ApprovalImpactKind::Added,
            ),
            Some(old) => {
                if !same_approval_gate(old, node) {
                    record_impact(
                        &mut recorded,
                        &mut impacts,
                        &node.id,
                        ApprovalImpactKind::Changed,
                    );
                }
            }
        }
    }
    for node in &base.nodes {
        if node.kind == GraphNodeKind::Approval && candidate.node(&node.id).is_none() {
            record_impact(
                &mut recorded,
                &mut impacts,
                &node.id,
                ApprovalImpactKind::Removed,
            );
        }
    }
    let base_trace = traced_approvals(&synthetic_trace(base));
    let candidate_trace = traced_approvals(&synthetic_trace(candidate));
    for id in &candidate_trace {
        if !base_trace.contains(id) && !recorded.contains(&(id.clone(), ApprovalImpactKind::Added))
        {
            record_impact(
                &mut recorded,
                &mut impacts,
                id,
                ApprovalImpactKind::NewlyRequired,
            );
        }
    }
    for id in &base_trace {
        if !candidate_trace.contains(id)
            && !recorded.contains(&(id.clone(), ApprovalImpactKind::Removed))
        {
            record_impact(
                &mut recorded,
                &mut impacts,
                id,
                ApprovalImpactKind::Bypassed,
            );
        }
    }
    impacts.sort_by(|a, b| {
        a.node_id
            .cmp(&b.node_id)
            .then_with(|| a.kind.rank().cmp(&b.kind.rank()))
    });
    impacts
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewStatus {
    Ready,
    Publishing,
    Failed,
    Published(u64),
    RolledBack(u64),
}

impl PreviewStatus {
    pub fn label(self) -> String {
        match self {
            Self::Ready => "Ready".to_owned(),
            Self::Publishing => "Publishing".to_owned(),
            Self::Failed => "Failed".to_owned(),
            Self::Published(version) => format!("Published version {version}"),
            Self::RolledBack(version) => format!("Rolled back to version {version}"),
        }
    }
}

fn graph_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= GRAPH_MAX_ID_CHARS
        && !value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphPreviewState {
    published: GraphRevision,
    previous: Option<GraphRevision>,
    base_version: u64,
    base_graph_id: String,
    base_document: GraphDocumentView,
    candidate: GraphDocumentView,
    authority: PreviewAuthority,
    diff: GraphDiff,
    trace: GraphTrace,
    impacts: Vec<ApprovalImpact>,
    status: PreviewStatus,
    error: Option<GraphPreviewError>,
    validation: Option<GraphValidationError>,
}

impl GraphPreviewState {
    pub fn new(
        published: GraphRevision,
        previous: Option<GraphRevision>,
        candidate: GraphDocumentView,
        authority: PreviewAuthority,
    ) -> Self {
        let base_version = published.version;
        let base_graph_id = published.graph_id.clone();
        let base_document = published.document.clone();
        let mut state = Self {
            base_version,
            base_graph_id,
            base_document,
            published,
            previous,
            candidate,
            authority,
            diff: GraphDiff::default(),
            trace: GraphTrace {
                steps: Vec::new(),
                outcome: TraceOutcome::Invalid,
            },
            impacts: Vec::new(),
            status: PreviewStatus::Ready,
            error: None,
            validation: None,
        };
        state.refresh();
        state
    }

    fn refresh(&mut self) {
        self.validation = validate_graph(&self.candidate).err();
        self.diff = diff_graphs(&self.published.document, &self.candidate);
        self.trace = synthetic_trace(&self.candidate);
        self.impacts = approval_impacts(&self.published.document, &self.candidate);
    }

    pub fn published(&self) -> &GraphRevision {
        &self.published
    }

    pub fn previous(&self) -> Option<&GraphRevision> {
        self.previous.as_ref()
    }

    pub fn candidate(&self) -> &GraphDocumentView {
        &self.candidate
    }

    pub fn base_version(&self) -> u64 {
        self.base_version
    }

    pub fn authority(&self) -> PreviewAuthority {
        self.authority
    }

    pub fn diff(&self) -> &GraphDiff {
        &self.diff
    }

    pub fn trace(&self) -> &GraphTrace {
        &self.trace
    }

    pub fn impacts(&self) -> &[ApprovalImpact] {
        &self.impacts
    }

    pub fn status(&self) -> PreviewStatus {
        self.status
    }

    pub fn error(&self) -> Option<&GraphPreviewError> {
        self.error.as_ref()
    }

    pub fn validation(&self) -> Option<&GraphValidationError> {
        self.validation.as_ref()
    }

    pub fn is_stale(&self) -> bool {
        self.base_version != self.published.version
            || self.base_graph_id != self.published.graph_id
            || self.base_document != self.published.document
    }

    pub fn is_dirty(&self) -> bool {
        !self.diff.is_empty()
    }

    pub fn can_publish(&self) -> bool {
        self.authority.can_publish()
            && !self.is_stale()
            && self.validation.is_none()
            && self.is_dirty()
            && self.status != PreviewStatus::Publishing
    }

    pub fn can_rollback(&self) -> bool {
        self.authority.can_publish()
            && !self.is_stale()
            && self.previous.as_ref().is_some_and(|previous| {
                previous.graph_id == self.published.graph_id
                    && validate_graph(&previous.document).is_ok()
            })
            && self.status != PreviewStatus::Publishing
    }

    pub fn set_authority(&mut self, authority: PreviewAuthority) {
        if self.authority.can_publish() && !authority.can_publish() {
            self.status = PreviewStatus::Ready;
            self.error = None;
        }
        self.authority = authority;
    }

    pub fn sync_candidate(&mut self, candidate: GraphDocumentView) -> bool {
        if candidate == self.candidate {
            return false;
        }
        self.candidate = candidate;
        self.status = PreviewStatus::Ready;
        self.error = None;
        self.refresh();
        true
    }

    pub fn set_published(&mut self, published: GraphRevision) -> bool {
        if published == self.published {
            return false;
        }
        self.published = published;
        self.status = PreviewStatus::Ready;
        self.error = None;
        self.refresh();
        true
    }

    pub fn set_previous(&mut self, previous: Option<GraphRevision>) -> bool {
        if previous == self.previous {
            return false;
        }
        self.previous = previous;
        true
    }

    pub fn sync_props(
        &mut self,
        published: GraphRevision,
        previous: Option<GraphRevision>,
        candidate: GraphDocumentView,
        authority: PreviewAuthority,
    ) -> bool {
        if published == self.published
            && previous == self.previous
            && candidate == self.candidate
            && authority == self.authority
        {
            return false;
        }
        let reset = published != self.published
            || candidate != self.candidate
            || (self.authority.can_publish() && !authority.can_publish());
        self.published = published;
        self.previous = previous;
        self.candidate = candidate;
        self.authority = authority;
        if reset {
            self.status = PreviewStatus::Ready;
            self.error = None;
        }
        self.refresh();
        true
    }

    pub fn rebase(&mut self) {
        self.base_version = self.published.version;
        self.base_graph_id = self.published.graph_id.clone();
        self.base_document = self.published.document.clone();
        self.status = PreviewStatus::Ready;
        self.error = None;
    }

    fn check_intent(&self) -> Result<(), GraphPreviewError> {
        if !self.authority.can_publish() {
            return Err(GraphPreviewError::Forbidden);
        }
        if self.status == PreviewStatus::Publishing {
            return Err(GraphPreviewError::InvalidRevision(
                "a publish is already in progress".to_owned(),
            ));
        }
        if self.is_stale() {
            return Err(GraphPreviewError::Stale {
                expected: self.base_version,
                actual: self.published.version,
            });
        }
        if !graph_id_ok(&self.published.graph_id) {
            return Err(GraphPreviewError::InvalidGraph(
                GraphValidationError::InvalidId(self.published.graph_id.clone()),
            ));
        }
        Ok(())
    }

    pub fn publish_intent(&self) -> Result<PublishIntent, GraphPreviewError> {
        self.check_intent()?;
        if let Some(error) = &self.validation {
            return Err(GraphPreviewError::InvalidGraph(error.clone()));
        }
        if !self.is_dirty() {
            return Err(GraphPreviewError::NoChanges);
        }
        Ok(PublishIntent {
            graph_id: self.published.graph_id.clone(),
            expected_version: self.base_version,
            document: self.candidate.wire(),
        })
    }

    pub fn rollback_intent(&self) -> Result<RollbackIntent, GraphPreviewError> {
        self.check_intent()?;
        let Some(previous) = &self.previous else {
            return Err(GraphPreviewError::NoPrevious);
        };
        if previous.graph_id != self.published.graph_id {
            return Err(GraphPreviewError::InvalidRevision(
                "The previous revision belongs to a different graph.".to_owned(),
            ));
        }
        if let Err(error) = validate_graph(&previous.document) {
            return Err(GraphPreviewError::InvalidGraph(error));
        }
        Ok(RollbackIntent {
            graph_id: self.published.graph_id.clone(),
            expected_version: self.base_version,
            target_version: previous.version,
            document: previous.document.wire(),
        })
    }

    fn drift_error(
        &self,
        candidate: &GraphDocumentView,
        published: &GraphRevision,
        authority: PreviewAuthority,
        target: Option<&GraphRevision>,
    ) -> Option<GraphPreviewError> {
        if self.authority != authority {
            return Some(GraphPreviewError::Forbidden);
        }
        if self.candidate != *candidate {
            return Some(GraphPreviewError::InvalidRevision(
                "preview input changed while publishing".to_owned(),
            ));
        }
        if self.published != *published {
            return Some(GraphPreviewError::Stale {
                expected: published.version,
                actual: self.published.version,
            });
        }
        if let Some(target) = target {
            if self.previous.as_ref() != Some(target) {
                return Some(GraphPreviewError::InvalidRevision(
                    "rollback target changed while publishing".to_owned(),
                ));
            }
        }
        None
    }

    fn receipt_error(
        &self,
        graph_id: &str,
        expected: u64,
        document: &GraphWireDocument,
        revision: &GraphRevision,
    ) -> Option<GraphPreviewError> {
        if revision.graph_id != graph_id {
            return Some(GraphPreviewError::InvalidRevision(
                "publication receipt belongs to a different graph".to_owned(),
            ));
        }
        if self.is_stale() {
            return Some(GraphPreviewError::Stale {
                expected,
                actual: self.published.version,
            });
        }
        if expected.checked_add(1) != Some(revision.version) {
            return Some(GraphPreviewError::InvalidRevision(
                "malformed publication receipt: unexpected version".to_owned(),
            ));
        }
        if revision.document.wire() != *document {
            return Some(GraphPreviewError::InvalidRevision(
                "malformed publication receipt: document mismatch".to_owned(),
            ));
        }
        if let Err(error) = validate_graph(&revision.document) {
            return Some(GraphPreviewError::InvalidGraph(error));
        }
        None
    }

    fn commit(&mut self, revision: GraphRevision, status: PreviewStatus) {
        let old = std::mem::replace(&mut self.published, revision);
        self.previous = Some(old);
        self.base_version = self.published.version;
        self.base_graph_id = self.published.graph_id.clone();
        self.base_document = self.published.document.clone();
        self.candidate = self.published.document.clone();
        self.status = status;
        self.error = None;
        self.refresh();
    }

    pub fn publish(
        &mut self,
        port: &dyn GraphPreviewPort,
    ) -> Result<GraphRevision, GraphPreviewError> {
        let intent = self.publish_intent()?;
        let candidate = self.candidate.clone();
        let published = self.published.clone();
        let authority = self.authority;
        self.status = PreviewStatus::Publishing;
        self.error = None;
        match port.publish(&intent) {
            Ok(revision) => {
                if let Some(error) = self.drift_error(&candidate, &published, authority, None) {
                    self.status = PreviewStatus::Failed;
                    self.error = Some(error.clone());
                    return Err(error);
                }
                if let Some(error) = self.receipt_error(
                    &intent.graph_id,
                    intent.expected_version,
                    &intent.document,
                    &revision,
                ) {
                    self.status = PreviewStatus::Failed;
                    self.error = Some(error.clone());
                    return Err(error);
                }
                let version = revision.version;
                self.commit(revision.clone(), PreviewStatus::Published(version));
                Ok(revision)
            }
            Err(error) => {
                if let Some(error) = self.drift_error(&candidate, &published, authority, None) {
                    self.status = PreviewStatus::Failed;
                    self.error = Some(error.clone());
                    return Err(error);
                }
                self.status = PreviewStatus::Failed;
                self.error = Some(error.clone());
                Err(error)
            }
        }
    }

    pub fn rollback(
        &mut self,
        port: &dyn GraphPreviewPort,
    ) -> Result<GraphRevision, GraphPreviewError> {
        let intent = self.rollback_intent()?;
        let candidate = self.candidate.clone();
        let published = self.published.clone();
        let authority = self.authority;
        let target = self.previous.clone();
        self.status = PreviewStatus::Publishing;
        self.error = None;
        match port.rollback(&intent) {
            Ok(revision) => {
                if let Some(error) =
                    self.drift_error(&candidate, &published, authority, target.as_ref())
                {
                    self.status = PreviewStatus::Failed;
                    self.error = Some(error.clone());
                    return Err(error);
                }
                if let Some(error) = self.receipt_error(
                    &intent.graph_id,
                    intent.expected_version,
                    &intent.document,
                    &revision,
                ) {
                    self.status = PreviewStatus::Failed;
                    self.error = Some(error.clone());
                    return Err(error);
                }
                let version = revision.version;
                self.commit(revision.clone(), PreviewStatus::RolledBack(version));
                Ok(revision)
            }
            Err(error) => {
                if let Some(error) =
                    self.drift_error(&candidate, &published, authority, target.as_ref())
                {
                    self.status = PreviewStatus::Failed;
                    self.error = Some(error.clone());
                    return Err(error);
                }
                self.status = PreviewStatus::Failed;
                self.error = Some(error.clone());
                Err(error)
            }
        }
    }
}

#[component]
pub fn GraphPreview(
    published: GraphRevision,
    previous: Option<GraphRevision>,
    candidate: GraphDocumentView,
    authority: PreviewAuthority,
    port: GraphPreviewPortHandle,
    on_published: Option<EventHandler<GraphRevision>>,
) -> Element {
    let mut state = use_signal(|| {
        GraphPreviewState::new(
            published.clone(),
            previous.clone(),
            candidate.clone(),
            authority,
        )
    });
    let mut seen = use_signal(|| {
        (
            published.clone(),
            previous.clone(),
            candidate.clone(),
            authority,
        )
    });
    let props_changed = {
        let prev = seen.peek();
        prev.0 != published || prev.1 != previous || prev.2 != candidate || prev.3 != authority
    };
    if props_changed {
        seen.set((
            published.clone(),
            previous.clone(),
            candidate.clone(),
            authority,
        ));
        state.write().sync_props(
            published.clone(),
            previous.clone(),
            candidate.clone(),
            authority,
        );
    }
    let snapshot = state.read();
    let current = snapshot.published().clone();
    let previous_revision = snapshot.previous().cloned();
    let diff = snapshot.diff().clone();
    let trace = snapshot.trace().clone();
    let impacts = snapshot.impacts().to_vec();
    let status = snapshot.status();
    let shown_error = snapshot.error().map(graph_preview_error_copy);
    let shown_validation = snapshot.validation().cloned();
    let stale = snapshot.is_stale();
    let publishable = snapshot.can_publish();
    let rollbackable = snapshot.can_rollback();
    let authority_label = snapshot.authority().label();
    let base_version = snapshot.base_version();
    let stale_banner = stale_banner_copy(base_version, current.version);
    drop(snapshot);
    let publish_port = port.clone();
    let rollback_port = port.clone();
    let publish_emit = on_published.clone();
    let rollback_emit = on_published.clone();
    rsx! {
        div {
            class: "graph-preview",
            role: "region",
            aria_label: "Graph revision preview",
            div { class: "graph-preview-bar",
                span { class: "fx-muted", "Revision preview" }
                span {
                    class: "fx-muted",
                    "{current.graph_id} v{base_version} -> v{current.version}"
                }
                span { class: "fx-muted", "Role: {authority_label}" }
                span { class: "fx-muted", "{status.label()}" }
            }
            p {
                class: "fx-muted",
                role: "status",
                "Synthetic trace only: simulated locally in this preview. Nothing is executed or sent to a workflow engine."
            }
            if stale {
                p {
                    class: "fx-error",
                    role: "alert",
                    "{stale_banner}"
                }
            }
            if let Some(message) = shown_validation.as_ref() {
                p { class: "fx-error", role: "alert", "{message}" }
            }
            if let Some(message) = shown_error.as_ref() {
                p { class: "fx-error", role: "alert", "{message}" }
            }
            div { class: "graph-preview-diff", role: "region", aria_label: "Graph changes",
                p { class: "fx-muted", "Changes" }
                if diff.is_empty() {
                    p { class: "fx-muted", "No changes from the published revision" }
                }
                if !diff.nodes.is_empty() {
                    ul {
                        for node_diff in &diff.nodes {
                            {
                                let fields = if node_diff.fields.is_empty() {
                                    String::new()
                                } else {
                                    format!(" ({})", node_diff.fields.join(", "))
                                };
                                let symbol = node_diff.status.symbol();
                                let label = node_diff.status.label();
                                let id = node_diff.id.clone();
                                rsx! {
                                    li {
                                        key: "node-{id}",
                                        "{symbol} node {id} {label}{fields}"
                                    }
                                }
                            }
                        }
                    }
                }
                if !diff.edges.is_empty() {
                    ul {
                        for edge_diff in &diff.edges {
                            {
                                let fields = if edge_diff.fields.is_empty() {
                                    String::new()
                                } else {
                                    format!(" ({})", edge_diff.fields.join(", "))
                                };
                                let symbol = edge_diff.status.symbol();
                                let label = edge_diff.status.label();
                                let id = edge_diff.id.clone();
                                rsx! {
                                    li {
                                        key: "edge-{id}",
                                        "{symbol} connection {id} {label}{fields}"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "graph-preview-trace", role: "region", aria_label: "Synthetic trace",
                p { class: "fx-muted", "Synthetic trace" }
                if trace.steps.is_empty() {
                    p { class: "fx-muted", "No trace steps" }
                }
                ol {
                    for step in &trace.steps {
                        {
                            let via = step
                                .via_edge
                                .as_ref()
                                .map(|edge| format!(" via {edge}"))
                                .unwrap_or_default();
                            let visit = if step.visit > 1 {
                                format!(" visit {}", step.visit)
                            } else {
                                String::new()
                            };
                            let node_label = step.kind.label();
                            let key = format!("{}-{}", step.node_id, step.visit);
                            let id = step.node_id.clone();
                            rsx! {
                                li {
                                    key: "{key}",
                                    "{id} ({node_label}){via}{visit}"
                                }
                            }
                        }
                    }
                }
                p { class: "fx-muted", "{trace.outcome.label()}" }
            }
            div { class: "graph-preview-impacts", role: "region", aria_label: "Approval impacts",
                p { class: "fx-muted", "Approval impacts" }
                if impacts.is_empty() {
                    p { class: "fx-muted", "No approval impacts" }
                }
                ul {
                    for impact in &impacts {
                        {
                            let label = impact.kind.label();
                            let id = impact.node_id.clone();
                            rsx! {
                                li {
                                    key: "{id}-{label}",
                                    "Approval {id}: {label}"
                                }
                            }
                        }
                    }
                }
            }
            div { class: "graph-preview-actions",
                if stale {
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        onclick: move |_| {
                            state.write().rebase();
                        },
                        "Rebase"
                    }
                }
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    disabled: !publishable,
                    onclick: move |_| {
                        let result = state.write().publish(&*publish_port.0);
                        if let Ok(revision) = result {
                            if let Some(handler) = publish_emit.as_ref() {
                                handler.call(revision);
                            }
                        }
                    },
                    "Publish candidate"
                }
                if let Some(target) = previous_revision.as_ref() {
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        disabled: !rollbackable,
                        onclick: move |_| {
                            let result = state.write().rollback(&*rollback_port.0);
                            if let Ok(revision) = result {
                                if let Some(handler) = rollback_emit.as_ref() {
                                    handler.call(revision);
                                }
                            }
                        },
                        "Roll back to v{target.version}"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_editor::render_harness::{Live, held};
    use std::sync::Mutex;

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

    fn relabelled() -> GraphDocumentView {
        let mut document = chain();
        for node in &mut document.nodes {
            if node.id == "b" {
                node.label = cfg("Bravo");
            }
        }
        document
    }

    fn approval_chain(approver: &str, with_second: bool) -> GraphDocumentView {
        let mut gate = n("ap", GraphNodeKind::Approval, 1);
        gate.config = cfg(approver);
        if with_second {
            let mut second = n("ap2", GraphNodeKind::Approval, 2);
            second.config = cfg("{\"approver\":\"director\"}");
            GraphDocumentView::new(
                vec![
                    n("s", GraphNodeKind::Start, 0),
                    gate,
                    second,
                    n("a", GraphNodeKind::Task, 3),
                    n("e", GraphNodeKind::End, 4),
                ],
                vec![
                    e("e1", "s", "ap"),
                    e("e2", "ap", "ap2"),
                    e("e4", "ap2", "a"),
                    e("e3", "a", "e"),
                ],
            )
        } else {
            GraphDocumentView::new(
                vec![
                    n("s", GraphNodeKind::Start, 0),
                    gate,
                    n("a", GraphNodeKind::Task, 2),
                    n("e", GraphNodeKind::End, 3),
                ],
                vec![e("e1", "s", "ap"), e("e2", "ap", "a"), e("e3", "a", "e")],
            )
        }
    }

    fn branch(approval_first: bool) -> GraphDocumentView {
        let mut gate = n("c", GraphNodeKind::Condition, 1);
        gate.config = cfg("{\"conditionId\":\"route-1\"}");
        let mut approval = n("ap", GraphNodeKind::Approval, 2);
        approval.config = cfg("{\"approver\":\"finance-manager\"}");
        let (ap_edge, task_edge) = if approval_first {
            ("e2", "e3")
        } else {
            ("e3", "e2")
        };
        GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                gate,
                approval,
                n("a", GraphNodeKind::Task, 3),
                n("e", GraphNodeKind::End, 4),
            ],
            vec![
                e("e1", "s", "c"),
                e(ap_edge, "c", "ap"),
                e(task_edge, "c", "a"),
                e("e4", "ap", "e"),
                e("e5", "a", "e"),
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

    fn split_join() -> GraphDocumentView {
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

    fn joined_partial() -> GraphDocumentView {
        let mut fork = n("sp", GraphNodeKind::Split, 1);
        fork.config = cfg("{\"join\":\"j\"}");
        let mut gate = n("c", GraphNodeKind::Condition, 2);
        gate.config = cfg("{\"conditionId\":\"route-1\"}");
        GraphDocumentView::new(
            vec![
                n("s", GraphNodeKind::Start, 0),
                fork,
                gate,
                n("a", GraphNodeKind::Task, 3),
                n("a2", GraphNodeKind::Task, 4),
                n("b", GraphNodeKind::Task, 5),
                n("j", GraphNodeKind::Join, 6),
                n("e", GraphNodeKind::End, 7),
            ],
            vec![
                e("e1", "s", "sp"),
                e("e2", "sp", "c"),
                e("e3", "sp", "b"),
                e("e4", "c", "a"),
                e("e5", "c", "a2"),
                e("e6", "a", "j"),
                e("e7", "a2", "j"),
                e("e8", "b", "j"),
                e("e9", "j", "e"),
            ],
        )
    }

    fn revision(version: u64, document: GraphDocumentView) -> GraphRevision {
        GraphRevision::new("graph-1", version, document)
    }

    fn preview(
        published: GraphDocumentView,
        candidate: GraphDocumentView,
        authority: PreviewAuthority,
    ) -> GraphPreviewState {
        GraphPreviewState::new(revision(1, published), None, candidate, authority)
    }

    #[derive(Clone, PartialEq)]
    struct PreviewPayload {
        published: GraphRevision,
        previous: Option<GraphRevision>,
        candidate: GraphDocumentView,
        authority: PreviewAuthority,
        port: GraphPreviewPortHandle,
    }

    type Held = std::rc::Rc<std::cell::RefCell<Option<Signal<PreviewPayload>>>>;

    #[derive(Clone, PartialEq, Props)]
    struct PreviewRootProps {
        held_slot: Held,
        initial: PreviewPayload,
    }

    fn preview_root(props: PreviewRootProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held_slot.borrow_mut() = Some(current);
        let payload = current.read().clone();
        rsx! {
            GraphPreview {
                published: payload.published,
                previous: payload.previous,
                candidate: payload.candidate,
                authority: payload.authority,
                port: payload.port,
                on_published: None,
            }
        }
    }

    fn live_port(port: &std::sync::Arc<FakePort>) -> GraphPreviewPortHandle {
        GraphPreviewPortHandle(port.clone() as std::sync::Arc<dyn GraphPreviewPort>)
    }

    struct FakePort {
        version: u64,
        fail: Option<GraphPreviewError>,
        calls: Mutex<Vec<(String, u64, u64)>>,
    }

    impl FakePort {
        fn ok(version: u64) -> Self {
            Self {
                version,
                fail: None,
                calls: Mutex::new(Vec::new()),
            }
        }

        fn failing(error: GraphPreviewError) -> Self {
            Self {
                version: 0,
                fail: Some(error),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn calls(&self) -> Vec<(String, u64, u64)> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl GraphPreviewPort for FakePort {
        fn publish(&self, intent: &PublishIntent) -> Result<GraphRevision, GraphPreviewError> {
            self.calls
                .lock()
                .unwrap()
                .push(("publish".to_owned(), intent.expected_version, 0));
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            let document = GraphDocumentView::from_wire(intent.document.clone())
                .map_err(|error| GraphPreviewError::Port(format!("{error}")))?;
            Ok(GraphRevision::new(
                intent.graph_id.clone(),
                self.version,
                document,
            ))
        }

        fn rollback(&self, intent: &RollbackIntent) -> Result<GraphRevision, GraphPreviewError> {
            self.calls.lock().unwrap().push((
                "rollback".to_owned(),
                intent.expected_version,
                intent.target_version,
            ));
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            let document = GraphDocumentView::from_wire(intent.document.clone())
                .map_err(|error| GraphPreviewError::Port(format!("{error}")))?;
            Ok(GraphRevision::new(
                intent.graph_id.clone(),
                self.version,
                document,
            ))
        }
    }

    struct ForeignPort;

    impl GraphPreviewPort for ForeignPort {
        fn publish(&self, _intent: &PublishIntent) -> Result<GraphRevision, GraphPreviewError> {
            Ok(GraphRevision::new("graph-2", 2, chain()))
        }

        fn rollback(&self, _intent: &RollbackIntent) -> Result<GraphRevision, GraphPreviewError> {
            Ok(GraphRevision::new("graph-2", 4, chain()))
        }
    }

    struct WrongDocPort;

    impl GraphPreviewPort for WrongDocPort {
        fn publish(&self, intent: &PublishIntent) -> Result<GraphRevision, GraphPreviewError> {
            Ok(GraphRevision::new(
                intent.graph_id.clone(),
                intent.expected_version + 1,
                chain(),
            ))
        }

        fn rollback(&self, intent: &RollbackIntent) -> Result<GraphRevision, GraphPreviewError> {
            Ok(GraphRevision::new(
                intent.graph_id.clone(),
                intent.expected_version + 1,
                relabelled(),
            ))
        }
    }

    struct BadLayoutPort;

    impl GraphPreviewPort for BadLayoutPort {
        fn publish(&self, intent: &PublishIntent) -> Result<GraphRevision, GraphPreviewError> {
            let mut document = GraphDocumentView::from_wire(intent.document.clone())
                .map_err(|error| GraphPreviewError::Port(format!("{error}")))?;
            document.nodes[0].x = u32::MAX;
            Ok(GraphRevision::new(
                intent.graph_id.clone(),
                intent.expected_version + 1,
                document,
            ))
        }

        fn rollback(&self, intent: &RollbackIntent) -> Result<GraphRevision, GraphPreviewError> {
            let mut document = GraphDocumentView::from_wire(intent.document.clone())
                .map_err(|error| GraphPreviewError::Port(format!("{error}")))?;
            document.nodes[0].x = u32::MAX;
            Ok(GraphRevision::new(
                intent.graph_id.clone(),
                intent.expected_version + 1,
                document,
            ))
        }
    }

    #[test]
    fn diff_reports_added_removed_and_changed_nodes_and_edges() {
        let mut candidate = chain();
        for node in &mut candidate.nodes {
            if node.id == "a" {
                node.label = cfg("Alpha");
            }
        }
        candidate.nodes.retain(|node| node.id != "b");
        candidate.edges.retain(|edge| edge.id != "e3");
        for edge in &mut candidate.edges {
            if edge.id == "e2" {
                edge.to = "e".to_owned();
            }
        }
        let diff = diff_graphs(&chain(), &candidate);
        assert_eq!(
            diff.nodes,
            vec![
                GraphNodeDiff {
                    id: "a".to_owned(),
                    status: DiffStatus::Changed,
                    fields: vec!["label"],
                },
                GraphNodeDiff {
                    id: "b".to_owned(),
                    status: DiffStatus::Removed,
                    fields: Vec::new(),
                },
            ]
        );
        assert_eq!(
            diff.edges,
            vec![
                GraphEdgeDiff {
                    id: "e2".to_owned(),
                    status: DiffStatus::Changed,
                    fields: vec!["to"],
                },
                GraphEdgeDiff {
                    id: "e3".to_owned(),
                    status: DiffStatus::Removed,
                    fields: Vec::new(),
                },
            ]
        );
        assert!(!diff.is_empty());
        assert!(diff_graphs(&chain(), &chain()).is_empty());
    }

    #[test]
    fn diff_on_relabelled_candidate_reports_only_the_label() {
        let diff = diff_graphs(&chain(), &relabelled());
        assert_eq!(
            diff.nodes,
            vec![GraphNodeDiff {
                id: "b".to_owned(),
                status: DiffStatus::Changed,
                fields: vec!["label"],
            }]
        );
        assert!(diff.edges.is_empty());
    }

    #[test]
    fn synthetic_trace_walks_the_chain_to_the_end() {
        let trace = synthetic_trace(&chain());
        assert_eq!(trace.outcome, TraceOutcome::ReachedEnd);
        let ids: Vec<&str> = trace
            .steps
            .iter()
            .map(|step| step.node_id.as_str())
            .collect();
        assert_eq!(ids, vec!["s", "a", "b", "e"]);
        assert_eq!(trace.steps[0].via_edge, None);
        assert_eq!(trace.steps[1].via_edge.as_deref(), Some("e1"));
        assert_eq!(trace.steps[3].via_edge.as_deref(), Some("e3"));
        assert!(trace.steps.iter().all(|step| step.visit == 1));
    }

    #[test]
    fn synthetic_trace_takes_the_first_sorted_branch_and_exits_the_loop() {
        let trace = synthetic_trace(&looped());
        assert_eq!(trace.outcome, TraceOutcome::ReachedEnd);
        let ids: Vec<&str> = trace
            .steps
            .iter()
            .map(|step| step.node_id.as_str())
            .collect();
        assert_eq!(ids, vec!["s", "c", "t", "l", "e"]);
        assert_eq!(trace.steps[2].via_edge.as_deref(), Some("e2"));
        assert_eq!(trace.steps[3].via_edge.as_deref(), Some("e3"));
        assert_eq!(trace.steps[3].kind, GraphNodeKind::Loop);
    }

    #[test]
    fn synthetic_trace_refuses_invalid_graphs() {
        let mut invalid = chain();
        invalid.nodes.retain(|node| node.id != "e");
        let trace = synthetic_trace(&invalid);
        assert_eq!(trace.outcome, TraceOutcome::Invalid);
        assert!(trace.steps.is_empty());
    }

    #[test]
    fn synthetic_trace_stops_incomplete_at_split_without_completing_one_branch() {
        assert!(validate_graph(&split_join()).is_ok());
        let trace = synthetic_trace(&split_join());
        assert_eq!(trace.outcome, TraceOutcome::Incomplete("sp".to_owned()));
        assert_ne!(trace.outcome, TraceOutcome::ReachedEnd);
        let ids: Vec<&str> = trace
            .steps
            .iter()
            .map(|step| step.node_id.as_str())
            .collect();
        assert_eq!(ids, vec!["s", "sp"]);
        assert!(trace.outcome.label().contains("incomplete"));
    }

    #[test]
    fn synthetic_trace_partial_parallel_branch_is_incomplete_not_complete() {
        assert!(validate_graph(&joined_partial()).is_ok());
        let trace = synthetic_trace(&joined_partial());
        assert_eq!(trace.outcome, TraceOutcome::Incomplete("sp".to_owned()));
        assert_ne!(trace.outcome, TraceOutcome::ReachedEnd);
        let ids: Vec<&str> = trace
            .steps
            .iter()
            .map(|step| step.node_id.as_str())
            .collect();
        assert_eq!(ids, vec!["s", "sp"]);
        assert_eq!(trace.steps[1].kind, GraphNodeKind::Split);
        assert!(trace.outcome.label().contains("incomplete"));
    }

    #[test]
    fn impacts_report_added_and_changed_approvals() {
        let base = approval_chain("{\"approver\":\"finance-manager\"}", false);
        let candidate = approval_chain("{\"approver\":\"director\"}", true);
        assert_eq!(
            approval_impacts(&base, &candidate),
            vec![
                ApprovalImpact {
                    node_id: "ap".to_owned(),
                    kind: ApprovalImpactKind::Changed,
                },
                ApprovalImpact {
                    node_id: "ap2".to_owned(),
                    kind: ApprovalImpactKind::Added,
                },
            ]
        );
    }

    #[test]
    fn impacts_report_bypassed_and_newly_required_approvals() {
        assert_eq!(
            approval_impacts(&branch(true), &branch(false)),
            vec![ApprovalImpact {
                node_id: "ap".to_owned(),
                kind: ApprovalImpactKind::Bypassed,
            }]
        );
        assert_eq!(
            approval_impacts(&branch(false), &branch(true)),
            vec![ApprovalImpact {
                node_id: "ap".to_owned(),
                kind: ApprovalImpactKind::NewlyRequired,
            }]
        );
    }

    #[test]
    fn impacts_report_removed_approval_without_a_bypass_duplicate() {
        let mut candidate = branch(true);
        candidate.nodes.retain(|node| node.id != "ap");
        candidate
            .edges
            .retain(|edge| edge.from != "ap" && edge.to != "ap");
        assert_eq!(
            approval_impacts(&branch(true), &candidate),
            vec![ApprovalImpact {
                node_id: "ap".to_owned(),
                kind: ApprovalImpactKind::Removed,
            }]
        );
    }

    #[test]
    fn publisher_publishes_the_candidate_and_commits_the_new_version() {
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        assert!(state.is_dirty());
        assert!(state.can_publish());
        let intent = state.publish_intent().unwrap();
        assert_eq!(intent.graph_id, "graph-1");
        assert_eq!(intent.expected_version, 1);
        assert_eq!(intent.document.nodes.len(), 4);
        let port = FakePort::ok(2);
        let committed = state.publish(&port).unwrap();
        assert_eq!(committed.version, 2);
        assert_eq!(state.published().version, 2);
        assert_eq!(state.previous().map(|rev| rev.version), Some(1));
        assert_eq!(state.base_version(), 2);
        assert_eq!(state.status(), PreviewStatus::Published(2));
        assert!(!state.is_dirty());
        assert!(!state.can_publish());
        assert_eq!(port.calls(), vec![("publish".to_owned(), 1, 0)]);
    }

    #[test]
    fn viewer_and_editor_cannot_publish_or_roll_back() {
        for authority in [PreviewAuthority::Viewer, PreviewAuthority::Editor] {
            let mut state = GraphPreviewState::new(
                revision(1, chain()),
                Some(revision(0, chain())),
                relabelled(),
                authority,
            );
            assert!(!state.can_publish());
            assert!(!state.can_rollback());
            assert_eq!(state.publish_intent(), Err(GraphPreviewError::Forbidden));
            assert_eq!(state.rollback_intent(), Err(GraphPreviewError::Forbidden));
            let port = FakePort::ok(2);
            assert_eq!(state.publish(&port), Err(GraphPreviewError::Forbidden));
            assert_eq!(state.rollback(&port), Err(GraphPreviewError::Forbidden));
            assert!(port.calls().is_empty());
            assert_eq!(state.published().version, 1);
        }
    }

    #[test]
    fn stale_preview_is_rejected_until_rebased() {
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        assert!(state.set_published(revision(9, chain())));
        assert!(state.is_stale());
        assert!(!state.can_publish());
        let stale = GraphPreviewError::Stale {
            expected: 1,
            actual: 9,
        };
        assert_eq!(state.publish_intent(), Err(stale.clone()));
        let port = FakePort::ok(10);
        assert_eq!(state.publish(&port), Err(stale));
        assert!(port.calls().is_empty());
        state.rebase();
        assert!(!state.is_stale());
        assert_eq!(state.publish_intent().unwrap().expected_version, 9);
        assert!(state.publish(&port).is_ok());
        assert_eq!(port.calls(), vec![("publish".to_owned(), 9, 0)]);
    }

    #[test]
    fn rollback_publishes_the_previous_revision_through_the_port() {
        let mut state = GraphPreviewState::new(
            revision(3, relabelled()),
            Some(revision(2, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        );
        let intent = state.rollback_intent().unwrap();
        assert_eq!(intent.expected_version, 3);
        assert_eq!(intent.target_version, 2);
        let port = FakePort::ok(4);
        let committed = state.rollback(&port).unwrap();
        assert_eq!(committed.version, 4);
        assert_eq!(state.status(), PreviewStatus::RolledBack(4));
        assert_eq!(state.published().document.wire(), chain().wire());
        assert_eq!(state.previous().map(|rev| rev.version), Some(3));
        assert_eq!(port.calls(), vec![("rollback".to_owned(), 3, 2)]);
    }

    #[test]
    fn rollback_without_a_previous_revision_is_rejected() {
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        assert!(!state.can_rollback());
        assert_eq!(state.rollback_intent(), Err(GraphPreviewError::NoPrevious));
        let port = FakePort::ok(2);
        assert_eq!(state.rollback(&port), Err(GraphPreviewError::NoPrevious));
        assert!(port.calls().is_empty());
    }

    #[test]
    fn invalid_candidate_blocks_publish_and_leaves_no_trace() {
        let mut invalid = chain();
        invalid.nodes.retain(|node| node.id != "e");
        let state = preview(chain(), invalid, PreviewAuthority::Publisher);
        assert_eq!(state.validation(), Some(&GraphValidationError::MissingEnd));
        assert_eq!(state.trace().outcome, TraceOutcome::Invalid);
        assert!(!state.can_publish());
        assert_eq!(
            state.publish_intent(),
            Err(GraphPreviewError::InvalidGraph(
                GraphValidationError::MissingEnd
            ))
        );
    }

    #[test]
    fn unchanged_candidate_cannot_be_published() {
        let state = preview(chain(), chain(), PreviewAuthority::Publisher);
        assert!(!state.is_dirty());
        assert!(!state.can_publish());
        assert_eq!(state.publish_intent(), Err(GraphPreviewError::NoChanges));
    }

    #[test]
    fn port_stale_rejection_is_stored_without_committing() {
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        let failure = GraphPreviewError::Stale {
            expected: 1,
            actual: 5,
        };
        let port = FakePort::failing(failure.clone());
        assert_eq!(state.publish(&port), Err(failure.clone()));
        assert_eq!(state.status(), PreviewStatus::Failed);
        assert_eq!(state.error(), Some(&failure));
        assert_eq!(state.published().version, 1);
        assert!(state.is_dirty());
        assert_eq!(port.calls(), vec![("publish".to_owned(), 1, 0)]);
        assert!(graph_preview_error_copy(&failure).contains("version 5"));
    }

    #[test]
    fn stale_or_foreign_receipt_never_replaces_the_preview() {
        let foreign = GraphPreviewError::InvalidRevision(
            "publication receipt belongs to a different graph".to_owned(),
        );
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        let stale = GraphPreviewError::InvalidRevision(
            "malformed publication receipt: unexpected version".to_owned(),
        );
        assert_eq!(state.publish(&FakePort::ok(1)), Err(stale.clone()));
        assert_eq!(state.status(), PreviewStatus::Failed);
        assert_eq!(state.error(), Some(&stale));
        assert_eq!(state.published().graph_id, "graph-1");
        assert_eq!(state.published().version, 1);
        assert_eq!(state.previous(), None);
        assert_eq!(state.base_version(), 1);
        assert_eq!(state.candidate(), &relabelled());
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        assert_eq!(state.publish(&ForeignPort), Err(foreign.clone()));
        assert_eq!(state.published().graph_id, "graph-1");
        assert_eq!(state.published().version, 1);
        assert_eq!(state.previous(), None);
        assert_eq!(state.base_version(), 1);
        assert_eq!(state.candidate(), &relabelled());
        let mut state = GraphPreviewState::new(
            revision(3, relabelled()),
            Some(revision(2, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        );
        let stale = GraphPreviewError::InvalidRevision(
            "malformed publication receipt: unexpected version".to_owned(),
        );
        assert_eq!(state.rollback(&FakePort::ok(3)), Err(stale.clone()));
        assert_eq!(state.error(), Some(&stale));
        assert_eq!(state.published().version, 3);
        assert_eq!(state.previous().map(|rev| rev.version), Some(2));
        assert_eq!(state.base_version(), 3);
        assert_eq!(state.candidate(), &relabelled());
        let mut state = GraphPreviewState::new(
            revision(3, relabelled()),
            Some(revision(2, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        );
        assert_eq!(state.rollback(&ForeignPort), Err(foreign));
        assert_eq!(state.published().graph_id, "graph-1");
        assert_eq!(state.published().version, 3);
        assert_eq!(state.previous().map(|rev| rev.version), Some(2));
        assert_eq!(state.base_version(), 3);
        assert_eq!(state.candidate(), &relabelled());
    }

    #[test]
    fn version_jump_or_mismatched_receipt_never_replaces_the_preview() {
        let jump = GraphPreviewError::InvalidRevision(
            "malformed publication receipt: unexpected version".to_owned(),
        );
        let mismatch = GraphPreviewError::InvalidRevision(
            "malformed publication receipt: document mismatch".to_owned(),
        );
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        assert_eq!(state.publish(&FakePort::ok(3)), Err(jump));
        assert_eq!(state.status(), PreviewStatus::Failed);
        assert_eq!(state.published().version, 1);
        assert_eq!(state.previous(), None);
        assert_eq!(state.base_version(), 1);
        assert_eq!(state.candidate(), &relabelled());
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        assert_eq!(state.publish(&WrongDocPort), Err(mismatch));
        assert_eq!(state.status(), PreviewStatus::Failed);
        assert_eq!(state.published().version, 1);
        assert_eq!(state.previous(), None);
        assert_eq!(state.base_version(), 1);
        assert_eq!(state.candidate(), &relabelled());
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        let bad_layout = GraphPreviewError::InvalidGraph(
            GraphValidationError::PositionOutOfBounds("s".to_owned()),
        );
        assert_eq!(state.publish(&BadLayoutPort), Err(bad_layout));
        assert_eq!(state.status(), PreviewStatus::Failed);
        assert_eq!(state.published().version, 1);
        assert_eq!(state.previous(), None);
        assert_eq!(state.base_version(), 1);
        assert_eq!(state.candidate(), &relabelled());
        let rollback_state = || {
            GraphPreviewState::new(
                revision(3, relabelled()),
                Some(revision(2, chain())),
                relabelled(),
                PreviewAuthority::Publisher,
            )
        };
        let mut state = rollback_state();
        let jump = GraphPreviewError::InvalidRevision(
            "malformed publication receipt: unexpected version".to_owned(),
        );
        assert_eq!(state.rollback(&FakePort::ok(5)), Err(jump));
        assert_eq!(state.status(), PreviewStatus::Failed);
        assert_eq!(state.published().version, 3);
        assert_eq!(state.previous().map(|rev| rev.version), Some(2));
        assert_eq!(state.base_version(), 3);
        assert_eq!(state.candidate(), &relabelled());
        let mut state = rollback_state();
        let mismatch = GraphPreviewError::InvalidRevision(
            "malformed publication receipt: document mismatch".to_owned(),
        );
        assert_eq!(state.rollback(&WrongDocPort), Err(mismatch));
        assert_eq!(state.status(), PreviewStatus::Failed);
        assert_eq!(state.published().version, 3);
        assert_eq!(state.previous().map(|rev| rev.version), Some(2));
        assert_eq!(state.base_version(), 3);
        assert_eq!(state.candidate(), &relabelled());
    }

    #[test]
    fn pending_publish_blocks_new_intents_and_port_calls() {
        let pending = GraphPreviewError::InvalidRevision(
            "a publish is already in progress".to_owned(),
        );
        let mut state = GraphPreviewState::new(
            revision(1, chain()),
            Some(revision(0, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        );
        state.status = PreviewStatus::Publishing;
        assert!(!state.can_publish());
        assert!(!state.can_rollback());
        assert_eq!(state.publish_intent(), Err(pending.clone()));
        assert_eq!(state.rollback_intent(), Err(pending.clone()));
        let port = FakePort::ok(2);
        assert_eq!(state.publish(&port), Err(pending.clone()));
        assert_eq!(state.rollback(&port), Err(pending));
        assert!(port.calls().is_empty());
        assert_eq!(state.status(), PreviewStatus::Publishing);
        assert_eq!(state.published().version, 1);
    }

    #[test]
    fn changed_input_while_pending_is_detected_before_receipt_commit() {
        let changed = GraphPreviewError::InvalidRevision(
            "preview input changed while publishing".to_owned(),
        );
        let mut alpha = chain();
        for node in &mut alpha.nodes {
            if node.id == "a" {
                node.label = cfg("Alpha");
            }
        }
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        let candidate = state.candidate().clone();
        let published = state.published().clone();
        assert_eq!(
            state.drift_error(&candidate, &published, PreviewAuthority::Publisher, None),
            None
        );
        assert!(state.sync_candidate(alpha.clone()));
        assert_eq!(
            state.drift_error(&candidate, &published, PreviewAuthority::Publisher, None),
            Some(changed)
        );
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        let candidate = state.candidate().clone();
        let published = state.published().clone();
        state.set_authority(PreviewAuthority::Editor);
        assert_eq!(
            state.drift_error(&candidate, &published, PreviewAuthority::Publisher, None),
            Some(GraphPreviewError::Forbidden)
        );
        let mut state = GraphPreviewState::new(
            revision(3, relabelled()),
            Some(revision(2, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        );
        let candidate = state.candidate().clone();
        let published = state.published().clone();
        let target = state.previous().cloned();
        assert_eq!(
            state.drift_error(
                &candidate,
                &published,
                PreviewAuthority::Publisher,
                target.as_ref()
            ),
            None
        );
        assert!(state.set_previous(Some(revision(1, alpha))));
        assert_eq!(
            state.drift_error(
                &candidate,
                &published,
                PreviewAuthority::Publisher,
                target.as_ref()
            ),
            Some(GraphPreviewError::InvalidRevision(
                "rollback target changed while publishing".to_owned(),
            ))
        );
    }

    #[test]
    fn published_change_and_rebase_while_pending_is_detected_before_receipt_commit() {
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        let candidate = state.candidate().clone();
        let published = state.published().clone();
        assert_eq!(
            state.drift_error(&candidate, &published, PreviewAuthority::Publisher, None),
            None
        );
        assert!(state.set_published(revision(9, chain())));
        let stale = GraphPreviewError::Stale {
            expected: 1,
            actual: 9,
        };
        assert_eq!(
            state.drift_error(&candidate, &published, PreviewAuthority::Publisher, None),
            Some(stale.clone())
        );
        state.rebase();
        assert!(!state.is_stale());
        assert_eq!(
            state.drift_error(&candidate, &published, PreviewAuthority::Publisher, None),
            Some(stale)
        );
        assert_eq!(state.published().version, 9);
        assert_eq!(state.candidate(), &relabelled());
        let mut state = GraphPreviewState::new(
            revision(3, relabelled()),
            Some(revision(2, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        );
        let candidate = state.candidate().clone();
        let published = state.published().clone();
        let target = state.previous().cloned();
        assert!(state.set_published(revision(9, relabelled())));
        state.rebase();
        assert_eq!(
            state.drift_error(
                &candidate,
                &published,
                PreviewAuthority::Publisher,
                target.as_ref()
            ),
            Some(GraphPreviewError::Stale {
                expected: 3,
                actual: 9,
            })
        );
        assert_eq!(state.published().version, 9);
        assert_eq!(state.previous().map(|rev| rev.version), Some(2));
    }

    #[test]
    fn invalid_graph_id_is_rejected_before_any_intent() {
        let state = GraphPreviewState::new(
            GraphRevision::new("bad id", 1, chain()),
            None,
            relabelled(),
            PreviewAuthority::Publisher,
        );
        assert_eq!(
            state.publish_intent(),
            Err(GraphPreviewError::InvalidGraph(
                GraphValidationError::InvalidId("bad id".to_owned())
            ))
        );
    }

    #[test]
    fn sync_and_authority_changes_refresh_publishability() {
        let mut state = preview(chain(), chain(), PreviewAuthority::Publisher);
        assert!(!state.sync_candidate(chain()));
        assert!(state.sync_candidate(relabelled()));
        assert!(state.can_publish());
        state.set_authority(PreviewAuthority::Editor);
        assert!(!state.can_publish());
        assert_eq!(state.publish_intent(), Err(GraphPreviewError::Forbidden));
        state.set_authority(PreviewAuthority::Publisher);
        assert!(state.can_publish());
    }

    #[test]
    fn revocation_via_sync_props_invalidates_staged_publish_and_rollback() {
        let mut state = GraphPreviewState::new(
            revision(1, chain()),
            Some(revision(0, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        );
        assert!(state.can_publish());
        assert!(state.can_rollback());
        assert!(state.publish_intent().is_ok());
        assert!(state.rollback_intent().is_ok());
        assert!(state.sync_props(
            revision(1, chain()),
            Some(revision(0, chain())),
            relabelled(),
            PreviewAuthority::Editor,
        ));
        assert!(!state.can_publish());
        assert!(!state.can_rollback());
        assert_eq!(state.publish_intent(), Err(GraphPreviewError::Forbidden));
        assert_eq!(state.rollback_intent(), Err(GraphPreviewError::Forbidden));
        let port = FakePort::ok(2);
        assert_eq!(state.publish(&port), Err(GraphPreviewError::Forbidden));
        assert_eq!(state.rollback(&port), Err(GraphPreviewError::Forbidden));
        assert!(port.calls().is_empty());
        assert_eq!(state.published().version, 1);
        assert!(!state.sync_props(
            revision(1, chain()),
            Some(revision(0, chain())),
            relabelled(),
            PreviewAuthority::Editor,
        ));
        assert!(state.sync_props(
            revision(1, chain()),
            Some(revision(0, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        ));
        assert!(state.can_publish());
        assert!(state.can_rollback());
    }

    #[test]
    fn candidate_change_via_sync_props_replaces_the_staged_intent() {
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        let staged = state.publish_intent().unwrap();
        let mut alpha = chain();
        for node in &mut alpha.nodes {
            if node.id == "a" {
                node.label = cfg("Alpha");
            }
        }
        assert!(state.sync_props(
            revision(1, chain()),
            None,
            alpha.clone(),
            PreviewAuthority::Publisher,
        ));
        let restaged = state.publish_intent().unwrap();
        assert_eq!(restaged.document, alpha.wire());
        assert_ne!(staged.document, restaged.document);
        assert!(state.sync_props(
            revision(1, chain()),
            None,
            chain(),
            PreviewAuthority::Publisher,
        ));
        assert!(!state.can_publish());
        assert_eq!(state.publish_intent(), Err(GraphPreviewError::NoChanges));
        assert!(state.sync_props(
            revision(1, chain()),
            None,
            alpha.clone(),
            PreviewAuthority::Publisher,
        ));
        let port = FakePort::ok(2);
        let committed = state.publish(&port).unwrap();
        assert_eq!(committed.document.wire(), alpha.wire());
        assert_eq!(port.calls(), vec![("publish".to_owned(), 1, 0)]);
    }

    #[test]
    fn previous_change_via_sync_props_retargets_or_removes_rollback() {
        let mut alpha = chain();
        for node in &mut alpha.nodes {
            if node.id == "a" {
                node.label = cfg("Alpha");
            }
        }
        let mut state = GraphPreviewState::new(
            revision(3, relabelled()),
            Some(revision(2, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        );
        assert_eq!(state.rollback_intent().unwrap().target_version, 2);
        assert!(state.sync_props(
            revision(3, relabelled()),
            Some(revision(1, alpha.clone())),
            relabelled(),
            PreviewAuthority::Publisher,
        ));
        let intent = state.rollback_intent().unwrap();
        assert_eq!(intent.expected_version, 3);
        assert_eq!(intent.target_version, 1);
        assert_eq!(intent.document, alpha.wire());
        assert!(state.sync_props(
            revision(3, relabelled()),
            None,
            relabelled(),
            PreviewAuthority::Publisher,
        ));
        assert!(!state.can_rollback());
        assert_eq!(state.rollback_intent(), Err(GraphPreviewError::NoPrevious));
        let port = FakePort::ok(4);
        assert_eq!(state.rollback(&port), Err(GraphPreviewError::NoPrevious));
        assert!(port.calls().is_empty());
    }

    #[test]
    fn published_change_via_sync_props_clears_failure_and_blocks_stale_rollback() {
        let mut state = GraphPreviewState::new(
            revision(1, chain()),
            Some(revision(0, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        );
        let failure = GraphPreviewError::Port("boom".to_owned());
        let failing = FakePort::failing(failure.clone());
        assert_eq!(state.publish(&failing), Err(failure));
        assert_eq!(state.status(), PreviewStatus::Failed);
        assert!(state.sync_props(
            revision(9, chain()),
            Some(revision(1, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        ));
        assert_eq!(state.status(), PreviewStatus::Ready);
        assert_eq!(state.error(), None);
        assert!(state.is_stale());
        assert!(!state.can_publish());
        assert!(!state.can_rollback());
        let stale = GraphPreviewError::Stale {
            expected: 1,
            actual: 9,
        };
        assert_eq!(state.publish_intent(), Err(stale.clone()));
        assert_eq!(state.rollback_intent(), Err(stale.clone()));
        let port = FakePort::ok(10);
        assert_eq!(state.rollback(&port), Err(stale));
        assert!(port.calls().is_empty());
        state.rebase();
        assert!(state.can_rollback());
        let intent = state.rollback_intent().unwrap();
        assert_eq!(intent.expected_version, 9);
        assert_eq!(intent.target_version, 1);
    }

    #[test]
    fn set_published_clears_failure_and_marks_the_preview_stale() {
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        let failing = FakePort::failing(GraphPreviewError::Port("boom".to_owned()));
        assert!(state.publish(&failing).is_err());
        assert_eq!(state.status(), PreviewStatus::Failed);
        assert!(state.set_published(revision(9, chain())));
        assert_eq!(state.status(), PreviewStatus::Ready);
        assert_eq!(state.error(), None);
        assert!(state.is_stale());
        assert!(!state.set_published(revision(9, chain())));
    }

    #[test]
    fn authority_loss_clears_failed_publish_state() {
        let mut state = GraphPreviewState::new(
            revision(1, chain()),
            Some(revision(0, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        );
        let failing = FakePort::failing(GraphPreviewError::Port("boom".to_owned()));
        assert!(state.publish(&failing).is_err());
        assert_eq!(state.status(), PreviewStatus::Failed);
        assert!(state.error().is_some());
        state.set_authority(PreviewAuthority::Editor);
        assert_eq!(state.status(), PreviewStatus::Ready);
        assert_eq!(state.error(), None);
        assert!(!state.can_publish());
        assert!(!state.can_rollback());
        state.set_authority(PreviewAuthority::Publisher);
        assert_eq!(state.status(), PreviewStatus::Ready);
        assert_eq!(state.error(), None);
        assert!(state.can_publish());
        let port = FakePort::ok(2);
        assert!(state.publish(&port).is_ok());
    }

    #[test]
    fn authority_loss_via_sync_props_clears_failed_publish_state() {
        let mut state = GraphPreviewState::new(
            revision(1, chain()),
            Some(revision(0, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        );
        let failing = FakePort::failing(GraphPreviewError::Port("boom".to_owned()));
        assert!(state.publish(&failing).is_err());
        assert_eq!(state.status(), PreviewStatus::Failed);
        assert!(state.sync_props(
            revision(1, chain()),
            Some(revision(0, chain())),
            relabelled(),
            PreviewAuthority::Editor,
        ));
        assert_eq!(state.status(), PreviewStatus::Ready);
        assert_eq!(state.error(), None);
        assert!(!state.can_publish());
        assert!(!state.can_rollback());
        assert_eq!(state.publish_intent(), Err(GraphPreviewError::Forbidden));
        assert_eq!(state.rollback_intent(), Err(GraphPreviewError::Forbidden));
        assert!(state.sync_props(
            revision(1, chain()),
            Some(revision(0, chain())),
            relabelled(),
            PreviewAuthority::Publisher,
        ));
        assert_eq!(state.error(), None);
        assert!(state.can_publish());
        assert!(state.can_rollback());
    }

    #[test]
    fn draft_change_clears_failed_publish_state() {
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        let failing = FakePort::failing(GraphPreviewError::Port("boom".to_owned()));
        assert!(state.publish(&failing).is_err());
        assert_eq!(state.status(), PreviewStatus::Failed);
        let mut alpha = chain();
        for node in &mut alpha.nodes {
            if node.id == "a" {
                node.label = cfg("Alpha");
            }
        }
        assert!(state.sync_candidate(alpha));
        assert_eq!(state.status(), PreviewStatus::Ready);
        assert_eq!(state.error(), None);
        assert!(state.can_publish());
    }

    #[test]
    fn preview_mount_renders_diff_and_role() {
        let port = std::sync::Arc::new(FakePort::ok(2));
        let held = held();
        let live = Live::start(
            preview_root,
            PreviewRootProps {
                held_slot: held.clone(),
                initial: PreviewPayload {
                    published: revision(1, chain()),
                    previous: Some(revision(0, chain())),
                    candidate: relabelled(),
                    authority: PreviewAuthority::Publisher,
                    port: live_port(&port),
                },
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("graph-1 v1 -> v1"), "{text}");
        assert!(text.contains("Role: Publisher"), "{text}");
        assert!(text.contains("node b changed (label)"), "{text}");
        assert!(text.contains("Publish candidate"), "{text}");
        assert!(!live.button_disabled("Publish candidate"), "{text}");
        assert!(port.calls().is_empty());
    }

    #[test]
    fn preview_publish_commit_survives_rerender_then_stale_revocation_blocks() {
        let port = std::sync::Arc::new(FakePort::ok(2));
        let held = held();
        let mut live = Live::start(
            preview_root,
            PreviewRootProps {
                held_slot: held.clone(),
                initial: PreviewPayload {
                    published: revision(1, chain()),
                    previous: Some(revision(0, chain())),
                    candidate: relabelled(),
                    authority: PreviewAuthority::Publisher,
                    port: live_port(&port),
                },
            },
            held,
        );
        live.click("Publish candidate");
        assert_eq!(port.calls(), vec![("publish".to_owned(), 1, 0)]);
        let text = live.text();
        assert!(text.contains("Published version 2"), "{text}");
        assert!(text.contains("graph-1 v2 -> v2"), "{text}");
        assert!(
            text.contains("No changes from the published revision"),
            "{text}"
        );
        live.set(PreviewPayload {
            published: revision(9, chain()),
            previous: Some(revision(1, chain())),
            candidate: relabelled(),
            authority: PreviewAuthority::Viewer,
            port: live_port(&port),
        });
        let text = live.text();
        assert!(text.contains("Stale preview"), "{text}");
        assert!(text.contains("Role: Viewer"), "{text}");
        assert!(text.contains("graph-1 v2 -> v9"), "{text}");
        assert!(live.button_disabled("Publish candidate"), "{text}");
        live.click("Publish candidate");
        assert_eq!(port.calls().len(), 1);
        live.click("Rebase");
        let text = live.text();
        assert!(!text.contains("Stale preview"), "{text}");
        assert!(text.contains("graph-1 v9 -> v9"), "{text}");
        assert!(live.button_disabled("Publish candidate"), "{text}");
        assert_eq!(port.calls().len(), 1);
    }

    #[test]
    fn revision_change_and_invalid_edit_block_publish() {
        let mut state = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        assert!(state.can_publish());
        assert_eq!(state.publish_intent().unwrap().expected_version, 1);
        let mut other = chain();
        for node in &mut other.nodes {
            if node.id == "a" {
                node.label = cfg("Alpha");
            }
        }
        assert!(state.set_published(revision(1, other)));
        assert!(state.is_stale());
        assert!(!state.can_publish());
        let stale = GraphPreviewError::Stale {
            expected: 1,
            actual: 1,
        };
        assert_eq!(state.publish_intent(), Err(stale.clone()));
        let message = graph_preview_error_copy(&stale);
        assert!(
            message.contains("published revision has changed"),
            "{message}"
        );
        assert!(
            !message.contains("but version 1 is now published"),
            "{message}"
        );
        let banner = stale_banner_copy(1, 1);
        assert!(banner.contains("published revision has changed"), "{banner}");
        assert!(!banner.contains("version 1 is now published"), "{banner}");
        assert!(graph_preview_error_copy(&GraphPreviewError::Stale {
            expected: 1,
            actual: 9,
        })
        .contains("but version 9 is now published"));
        assert!(stale_banner_copy(1, 9).contains("version 9 is now published"));
        let port = FakePort::ok(2);
        assert_eq!(state.publish(&port), Err(stale.clone()));
        assert!(port.calls().is_empty());
        state.rebase();
        assert!(!state.is_stale());
        assert!(state.can_publish());
        let mut invalid = relabelled();
        invalid.nodes.retain(|node| node.id != "e");
        assert!(state.sync_candidate(invalid));
        assert_eq!(state.validation(), Some(&GraphValidationError::MissingEnd));
        assert_eq!(state.trace().outcome, TraceOutcome::Invalid);
        assert!(!state.can_publish());
        let invalid_graph = GraphPreviewError::InvalidGraph(GraphValidationError::MissingEnd);
        assert_eq!(state.publish_intent(), Err(invalid_graph.clone()));
        assert_eq!(state.publish(&port), Err(invalid_graph));
        assert!(port.calls().is_empty());
        assert_eq!(state.published().version, 1);
        let mut foreign = preview(chain(), relabelled(), PreviewAuthority::Publisher);
        assert!(foreign.set_published(GraphRevision::new("graph-2", 1, chain())));
        assert!(foreign.is_stale());
        assert!(!foreign.can_publish());
        assert_eq!(foreign.publish_intent(), Err(stale));
    }

    #[test]
    fn invalid_or_foreign_previous_revision_blocks_rollback() {
        let mut invalid_previous = chain();
        invalid_previous.nodes.retain(|node| node.id != "e");
        let mut state = GraphPreviewState::new(
            revision(2, relabelled()),
            Some(revision(1, invalid_previous)),
            relabelled(),
            PreviewAuthority::Publisher,
        );
        assert!(!state.can_rollback());
        let invalid_graph = GraphPreviewError::InvalidGraph(GraphValidationError::MissingEnd);
        assert_eq!(state.rollback_intent(), Err(invalid_graph.clone()));
        let port = FakePort::ok(3);
        assert_eq!(state.rollback(&port), Err(invalid_graph));
        assert!(port.calls().is_empty());
        assert!(state.set_previous(Some(GraphRevision::new("graph-2", 1, chain()))));
        assert!(!state.can_rollback());
        assert_eq!(
            state.rollback_intent(),
            Err(GraphPreviewError::InvalidRevision(
                "The previous revision belongs to a different graph.".to_owned()
            ))
        );
    }
}
